//! @brief 공개 프로젝트 보존 ZIP의 봉인 파일과 개정·이력·스냅샷 연결을 읽는다.

mod export;
mod installation;
mod publication;
mod receive;

pub use export::{build_project_archive, preview_project_archive};
pub(crate) use export::normalize_zip_version;
pub(crate) use publication::{ARCHIVE_CHUNK_BYTES, ARCHIVE_EXPORT_PROFILE, MAX_PUBLICATIONS, ArchiveBuildRequest, Publication};
pub(crate) use receive::{ARCHIVE_RECEIVE_PROFILE, ARCHIVE_RECEIVE_METHODS, ARCHIVE_RECEIVE_MAX, ReceiveRequest, Receiver};

use crate::canonical::sha256;
use crate::history::{Edit, EditTarget, History};
use crate::physical_setup::conditions;
use crate::project::{read_bounded, read_limited, register_archive_state};
use crate::{Error, Project, Result, Revision, canonical_bytes, canonical_hash};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use unicode_casefold::UnicodeCaseFold;
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;
use zip::{CompressionMethod, ZipArchive};

/// @brief 실제 저장 ZIP의 순서, 일반 파일 구조와 원래 해시를 모두 재확인한다.
pub(crate) fn verify_stored_members<'a>(raw: &[u8], members: impl ExactSizeIterator<Item=(&'a str,u64,&'a str)>) -> Result<()>
{
    let mut archive = ZipArchive::new(Cursor::new(raw))
        .map_err(|_| Error::Integrity("교환 ZIP의 저장 형식을 다시 읽을 수 없습니다."))?;
    if archive.len() != members.len()
    {
        return Err(Error::Integrity("교환 ZIP의 저장 파일 수가 검토와 다릅니다."));
    }
    for (index,(name,size,digest)) in members.enumerate()
    {
        let mut file = archive.by_index(index).map_err(|_| Error::Integrity("교환 ZIP의 원래 파일을 찾을 수 없습니다."))?;
        if file.name_raw() != name.as_bytes() || file.is_dir() || file.is_symlink() || file.encrypted()
            || file.compression() != CompressionMethod::Stored || file.size() != size || file.compressed_size() != size
            || file.unix_mode().is_some_and(|mode| !matches!(mode & 0o170000,0 | 0o100000))
        {
            return Err(Error::Integrity("교환 ZIP 파일의 이름, 종류 또는 길이가 검토와 다릅니다."));
        }
        let mut bytes = Vec::new();
        file.by_ref().take(size+1).read_to_end(&mut bytes)
            .map_err(|_| Error::Integrity("교환 ZIP에서 봉인 파일을 다시 읽을 수 없습니다."))?;
        if bytes.len() as u64 != size || sha256(&bytes) != digest
        {
            return Err(Error::Integrity("교환 ZIP 내부 파일의 원래 SHA-256 또는 내용이 다릅니다."));
        }
    }
    Ok(())
}


const PROFILE: &str = "rfad.project-archive/0.1";
const MANIFEST: &str = "manifest.json";
const INDEX: &str = "restore-index.json";
const MIB: u64 = 1024 * 1024;
const MAX_ZIP: u64 = 64 * MIB;
const MAX_FILES: usize = 512;
const MAX_INDEX: u64 = 4 * MIB;
const LIMITATIONS: [&str; 3] = [
    "현재 개정과 저장 기준점, 명령 이력, 고정 스냅샷 및 등록 원문을 보존합니다.",
    "작업/전송/요청 영수증, 실행 환경과 해석/출력 작업 기록은 묶음 범위 밖입니다.",
    "미확보 파일과 다른 저장 영역의 등록 원문은 누락 상태를 보존합니다. 복원만으로 계산하지 않습니다.",
];

type Archive = ZipArchive<Cursor<Vec<u8>>>;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct Reference
{
    uri: String,
    bytes: u64,
    sha256: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Manifest
{
    schema: String,
    project_id: Uuid,
    project_path: String,
    revision_id: Uuid,
    content_hash: String,
    files: Vec<Reference>,
    limitations: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Index
{
    schema: String,
    project: ProjectRecord,
    commands: BTreeMap<Uuid, Value>,
    snapshots: BTreeMap<Uuid, Value>,
    omitted: Vec<Omission>,
    unavailable_parents: Vec<Value>,
    scope: Value,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ProjectRecord
{
    path: String,
    current: Reference,
    saved: Reference,
    revisions: BTreeMap<Uuid, Reference>,
    history: ArchiveHistory,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ArchiveHistory
{
    undo: Vec<Uuid>,
    redo: Vec<Uuid>,
    head_revision: Uuid,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Omission
{
    reference: Reference,
    reason: String,
}

struct RevisionMeta
{
    schema: String,
    content_hash: String,
    parents: Vec<Uuid>,
    installation_hash: Option<String>,
}

fn original_index(root: &Path) -> Result<Option<Index>>
{
    let index = root.join("archive").join(INDEX);
    match read_limited(&index, MAX_INDEX)
    {
        Ok(raw) =>
        {
            let index: Index = serde_json::from_value(canonical_object(&raw)?)?;
            validate_path(&index.project.path)?;
            if index.schema != PROFILE || !index.project.path.starts_with("projects/")
            {
                return Err(Error::Integrity("보존된 원래 프로젝트의 경로 또는 형식이 다릅니다."));
            }
            Ok(Some(index))
        }
        Err(Error::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

pub(crate) fn archive_origin(root: &Path) -> Result<(Option<String>, BTreeSet<Uuid>)>
{
    Ok(match original_index(root)?
    {
        Some(index) => (Some(index.project.path), index.commands.into_keys().collect()),
        None => (None, BTreeSet::new()),
    })
}

/// @brief 복원한 ZIP의 색인에서 해당 산출물의 누락을 원래 참조와 대조한다.
pub(crate) fn artifact_was_omitted(root: &Path, reference: &Value) -> Result<bool>
{
    Ok(original_index(root)?.is_some_and(|index| index.omitted.iter().any(|item| {
        reference["uri"].as_str() == Some(item.reference.uri.as_str())
            && reference["sha256"].as_str() == Some(item.reference.sha256.as_str())
            && reference["bytes"].as_u64() == Some(item.reference.bytes)
    })))
}

pub(crate) fn original_snapshot(root: &Path, id: Uuid) -> Result<Option<Value>>
{
    Ok(original_index(root)?.and_then(|mut index| index.snapshots.remove(&id)))
}

/// @brief 받은 보존 묶음에서 동일 프로젝트에 등록된 계산 원문 또는 이전 사본의 대응을 찾는다.
pub(crate) fn original_copied_source(root: &Path, project: Uuid, source: &Value) -> Result<Vec<Value>>
{
    let mut references = Vec::new();
    if let Some(index) = original_index(root)?
    {
        for command in index.commands.values().filter(|command| command["project_id"] == json!(project))
        {
            if command["host_calculation"]["host_source"] == *source
            {
                references.push(source.clone());
            }
            references.extend(command["source_artifact_copies"].as_array().into_iter().flatten()
                .filter(|row| row["original_uri"] == source["uri"]).map(|row| row["copy"].clone()));
        }
    }
    Ok(references)
}

/// @brief 보존 묶음으로 수신한 원본 스냅샷의 목록을 읽는다.
pub(crate) fn original_snapshots(root: &Path) -> Result<BTreeMap<Uuid,Value>>
{
    Ok(original_index(root)?.map_or_else(BTreeMap::new, |index| index.snapshots))
}

/// @brief 받은 프로젝트의 기존 편집 명령과 부모 아티팩트 참조를 그대로 읽는다.
pub(crate) fn original_edit_commands(root: &Path) -> Result<BTreeMap<Uuid,Value>>
{
    Ok(original_index(root)?.map_or_else(BTreeMap::new, |index| index.commands))
}

pub(crate) type MeasurementPublications = BTreeMap<Uuid, (Uuid, Value, &'static str)>;

/// @brief 보존된 측정 기록 게시 명령에서 본문을 읽을 수 있는 고정 참조를 수집한다.
pub(crate) fn original_measurement_publications(root: &Path, project: Uuid) -> Result<MeasurementPublications>
{
    let mut records = BTreeMap::new();
    if let Some(index) = original_index(root)?
    {
        for command in index.commands.values()
        {
            let measurement = &command["measurement"];
            let collection = match measurement["operation"].as_str()
            {
                Some("record" | "import_record") => "records",
                Some("align") => "alignments",
                Some("compare_record") => "comparisons",
                _ => continue,
            };
            if command["project_id"] != json!(project)
            {
                continue;
            }
            let id: Uuid = serde_json::from_value(measurement["record_id"].clone())?;
            let revision: Uuid = serde_json::from_value(command["new_revision"].clone())?;
            let value = (revision, measurement["record_artifact"].clone(), collection);
            if records.get(&id).is_some_and(|previous| previous != &value)
            {
                return Err(Error::Integrity("측정 기록의 생성 개정 또는 게시 참조가 모호합니다."));
            }
            if !index.project.revisions.contains_key(&revision)
            {
                return Err(Error::MissingArtifact("측정 기록의 원래 프로젝트 개정을 찾을 수 없습니다."));
            }
            records.insert(id, value);
        }
    }
    Ok(records)
}

/// @brief 기존 보존 묶음을 검사하고 쓰기 없이 원래 개정과 보존 범위를 반환한다.
pub fn review_project_archive(path: &Path) -> Result<Value>
{
    Ok(verified_archive(path)?.summary)
}

/// @brief 데스크톱에서 대조한 보존 ZIP을 다시 열지 않고 실제 항목 수와 복원 범위를 반환한다.
pub(crate) fn verified_archive_scope(raw: Vec<u8>) -> Result<Value>
{
    let package = verified_archive_bytes(raw)?;
    let mut scope = package.summary;
    scope["zip_entries"] = json!(package.archive.len());
    Ok(scope)
}

/// @brief 검토한 ZIP과 새 프로젝트 폴더를 복원 해시에 함께 고정한다.
pub fn review_archive_for_restore(path: &Path, destination: &Path) -> Result<Value>
{
    let target = destination_path(destination)?;
    let mut package = verified_archive(path)?;
    set_restore_target(&mut package.summary, &target)?;
    Ok(package.summary)
}

/// @brief 검토 해시와 일치하는 개정, 이력, 스냅샷과 원문 사본을 새 프로젝트에 게시한다.
pub fn restore_project_archive(path: &Path, destination: &Path, reviewed_hash: &str) -> Result<Value>
{
    let target = destination_path(destination)?;
    let mut package = verified_archive(path)?;
    set_restore_target(&mut package.summary, &target)?;
    if package.summary["review_hash"] != reviewed_hash
    {
        return Err(Error::Conflict("ZIP 바이트 또는 대상 폴더가 검토 당시와 다릅니다."));
    }
    publish_verified_project(package, &target)
}

fn publish_verified_project(mut package: Verified, target: &Path) -> Result<Value>
{
    let staging = tempfile::Builder::new().prefix(".tracewave-restore-")
        .tempdir_in(target.parent().expect("복원 대상의 상위 폴더가 필요합니다."))?;
    let root = staging.path();
    let mut revisions = BTreeMap::new();
    let project = &package.index.project;
    for (id, reference) in &project.revisions
    {
        let raw = member_bytes(&mut package.archive, &format!("workspace/{}", reference.uri), reference.bytes)?;
        seal(root.join("revisions").join(id.to_string()).join("project.json"), &raw)?;
        revisions.insert(*id, Revision {id:*id, sha256:reference.sha256.clone(), bytes:reference.bytes});
    }
    for (id, snapshot) in &package.index.snapshots
    {
        let revision: Uuid = serde_json::from_value(snapshot["revision_id"].clone())?;
        let reference: Reference = serde_json::from_value(snapshot["artifact"].clone())?;
        let raw = member_bytes(&mut package.archive, &format!("workspace/{}", reference.uri), reference.bytes)?;
        seal(root.join("snapshots").join(revision.to_string()).join(id.to_string()).join("project.json"), &raw)?;
    }
    for reference in &package.manifest.files
    {
        if let Some(uri) = reference.uri.strip_prefix("workspace/")
        {
            let raw = member_bytes(&mut package.archive, &reference.uri, reference.bytes)?;
            if raw.len() as u64 != reference.bytes || sha256(&raw) != reference.sha256
            {
                return Err(Error::Integrity("복원할 봉인 원문의 바이트가 검토 값과 다릅니다."));
            }
            seal(root.join(uri), &raw)?;
        }
    }
    for (name, limit) in [(MANIFEST, 256 * 1024), (INDEX, MAX_INDEX)]
    {
        seal(root.join("archive").join(name), &member_bytes(&mut package.archive, name, limit)?)?;
    }
    seal(root.join("archive").join("review.json"), &canonical_bytes(&package.summary)?)?;
    let history = History {
        undo:project.history.undo.iter().map(|id| archive_edit(*id, &package.index.commands[id], package.manifest.project_id, root))
            .collect::<Result<_>>()?,
        redo:project.history.redo.iter().map(|id| archive_edit(*id, &package.index.commands[id], package.manifest.project_id, root))
            .collect::<Result<_>>()?,
    };
    register_archive_state(root, package.manifest.project_id, package.manifest.revision_id, package.saved, revisions, history)?;
    let reopened = Project::open(root)?;
    drop(reopened);
    publish_project_folder(root, target)?;
    Ok(package.summary)
}

struct Verified
{
    archive: Archive,
    manifest: Manifest,
    index: Index,
    saved: Uuid,
    summary: Value,
}

fn verified_archive(path: &Path) -> Result<Verified>
{
    verified_archive_bytes(read_limited(path, MAX_ZIP)?)
}

fn verified_archive_bytes(raw: Vec<u8>) -> Result<Verified>
{
    let digest = sha256(&raw);
    let count = central_entry_count(&raw,3..=MAX_FILES+1)?;
    let mut archive = ZipArchive::new(Cursor::new(raw)).map_err(zip_error)?;
    if archive.len() != count || archive.offset() != 0 || archive.has_overlapping_files().map_err(zip_error)?
    {
        return Err(Error::Integrity("ZIP의 실제 일반 파일 목록 또는 위치가 올바르지 않습니다."));
    }
    let names = check_members(&mut archive)?;
    let manifest: Manifest = serde_json::from_value(read_json(&mut archive, MANIFEST, 256 * 1024)?)?;
    if manifest.schema != PROFILE || manifest.limitations != LIMITATIONS
    {
        return Err(Error::Version("공개 프로젝트 보존 ZIP의 프로파일 또는 보존 범위가 다릅니다."));
    }
    validate_path(&manifest.project_path)?;
    if !manifest.project_path.strip_prefix("projects/").is_some_and(|name| !name.contains('/'))
        || manifest.project_path.chars().count() > 256 || !valid_digest(&manifest.content_hash)
        || manifest.files.len() + 1 != names.len()
    {
        return Err(Error::Integrity("프로젝트 경로, 개정 해시 또는 ZIP 파일 수가 다릅니다."));
    }
    let prefix = format!("workspace/{}/", manifest.project_path);
    let declared = verify_files(&mut archive, &manifest.files, &names, &prefix)?;
    let index: Index = serde_json::from_value(read_json(&mut archive, INDEX, MAX_INDEX)?)?;
    let saved = verify_index(&mut archive, &manifest, &declared, &index)?;
    let summary = json!({
        "profile":PROFILE,"archive_sha256":digest,"project_id":manifest.project_id,"path":manifest.project_path,
        "revision_id":manifest.revision_id,"saved_revision":saved,"content_hash":manifest.content_hash,
        "file_count":declared.len()-1,"revision_count":index.project.revisions.len(),"snapshot_count":index.snapshots.len(),
        "command_count":index.commands.len(),"undo_count":index.project.history.undo.len(),"redo_count":index.project.history.redo.len(),
        "omitted":index.omitted,"unavailable_parents":index.unavailable_parents,"scope":index.scope,
    });
    Ok(Verified {archive, manifest, index, saved, summary})
}

fn destination_path(path: &Path) -> Result<PathBuf>
{
    let leaf = path.file_name().and_then(|name| name.to_str())
        .ok_or(Error::Schema("복원 대상의 새 프로젝트 이름이 필요합니다."))?;
    validate_path(leaf)?;
    let parent = path.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let target = parent.canonicalize()?.join(leaf);
    match fs::symlink_metadata(&target)
    {
        Ok(_) => Err(Error::Conflict("복원할 경로에 이미 파일이나 프로젝트가 있습니다.")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(target),
        Err(error) => Err(error.into()),
    }
}

fn set_restore_target(summary: &mut Value, target: &Path) -> Result<()>
{
    let destination = target.to_str().ok_or(Error::Schema("복원 경로는 UTF-8이어야 합니다."))?;
    summary["target_project"] = json!(destination);
    summary["review_hash"] = json!(canonical_hash(&json!([summary["archive_sha256"], destination, summary["path"]]))?);
    Ok(())
}

fn archive_edit(command_id: Uuid, command: &Value, project_id: Uuid, root: &Path) -> Result<Edit>
{
    let forward = &command["command"];
    let inverse = &command["inverse_command"];
    let source = crate::project::copper_archive_source(forward);
    let load = |key: &str| -> Result<Value> {
        let revision: Uuid = serde_json::from_value(command[key].clone())?;
        let document = root.join("revisions").join(revision.to_string()).join("project.json");
        Ok(serde_json::from_slice(&read_bounded(&document)?)?)
    };
    let mut undo_changed_ids = None;
    let mut changed_ids = if forward["type"] == conditions::archive::COMMAND
    {
        vec![crate::physical_setup::identity(&forward["payload"]["record_id"])?]
    }
    else if forward["type"] == crate::project::ANNOTATION_COMMAND || inverse["type"] == crate::project::ANNOTATION_COMMAND
    {
        if forward["type"] != inverse["type"]
        {
            return Err(Error::Integrity("도면 치수 설정의 원명령과 역명령의 유형이 다릅니다."));
        }
        Vec::new()
    }
    else if forward["type"] == crate::project::template::ARCHIVE_COMMAND || inverse["type"] == crate::project::template::ARCHIVE_COMMAND
    {
        crate::project::template::archive_changed_ids(forward,inverse)?
    }
    else if crate::project::precision::supported_archive(&command["precision_editor"])
    {
        let (redo,undo) = crate::project::precision::archive_commands(&load("old_revision")?,&load("new_revision")?,forward,inverse)?;
        undo_changed_ids = Some(undo);
        redo
    }
    else if command.get("pcb_editor").is_some()
    {
        let before = load("old_revision")?;
        let after = load("new_revision")?;
        crate::project::pcb_features::archive_commands(&before,&after,forward,inverse)?;
        crate::project::copper_archive_source(forward)["payload"]["changes"].as_array().ok_or(Error::Integrity("PCB 편집의 원래 변경 목록이 없습니다."))?
            .iter().map(|item| Ok(serde_json::from_value(item["id"].clone())?)).collect::<Result<Vec<_>>>()?
    }
    else if let Some(changed) = crate::project::archived_geometry_ids(forward, || load("old_revision"))?
    {
        changed
    }
    else if source["type"] == "board.set" || crate::project::is_parameter_archive(forward)
    {
        let before = load("old_revision")?;
        let after = load("new_revision")?;
        if source["type"] == "board.set"
        {
            crate::project::board_history_ids(&before, &after)?
        }
        else
        {
            crate::project::parameter_history_ids(&before, &after, forward)?
        }
    }
    else if forward["type"] == "pcb_stackup.apply" || inverse["type"] == "pcb_stackup.apply"
    {
        if forward["type"] != inverse["type"]
        {
            return Err(Error::Integrity("PCB 적층 명령과 역명령의 유형이 다릅니다."));
        }
        crate::pcb_selection::selection_changed_ids(project_id, &inverse["payload"], &forward["payload"])?
    }
    else
    {
        let mut ids = BTreeSet::new();
        for operation in [forward, inverse]
        {
            let operation = crate::project::copper_archive_source(operation);
            if operation["type"].as_str().is_some_and(|name| name.starts_with("metadata."))
            {
                ids.insert(project_id);
            }
            edit_ids(&operation["payload"], &mut ids);
        }
        ids.into_iter().collect()
    };
    for id in crate::project::copper_history_ids(forward, inverse)?
    {
        if !changed_ids.contains(&id)
        {
            changed_ids.push(id);
        }
    }
    Ok(Edit {
        before:serde_json::from_value(command["old_revision"].clone())?,
        after:serde_json::from_value(command["new_revision"].clone())?,
        command_id:Some(command_id),
        target:EditTarget::Archive {
            changed_ids,
            undo_changed_ids,
            undo_invalidation: archived_invalidation(inverse),
            redo_invalidation: archived_invalidation(forward),
        },
    })
}

fn archived_invalidation(mut operation: &Value) -> Vec<String>
{
    const DESIGN: &[&str] = &["geometry", "physics", "network", "metrics", "assessment", "exports"];
    let mut name = operation["type"].as_str().unwrap_or_default();
    while matches!(name, "pcb.copper-pour.replay" | "pcb.features.replay")
    {
        operation = &operation["payload"]["command"];
        name = operation["type"].as_str().unwrap_or_default();
    }
    let data = &operation["payload"];
    let mut scopes = vec!["revision"];
    match name
    {
        "metadata.set" | "metadata.rename" | "metadata.describe" => scopes.push("exports.metadata"),
        "network.library.replace" => scopes.extend(["network", "metrics", "assessment", "exports"]),
        "measurement.registry.replace" => scopes.extend(["measurement", "exports"]),
        "measurement.workspace.replace" =>
        {
            scopes.extend(["measurement", "exports"]);
            if !data["network"].is_null()
            {
                scopes.extend(["network", "metrics", "assessment"]);
            }
        }
        "target.set" | "target.remove" => scopes.extend(["metrics", "assessment", "exports"]),
        "target.constraints.set" => scopes.extend(["design_checks", "metrics", "assessment", "exports"]),
        "connection.set" | "connection.remove" | "manufacturing_profile.set" | "manufacturing_profile.remove" =>
            scopes.extend(["design_checks", "assessment", "exports"]),
        "solver.conditions.insert" | "solver.conditions.remove" => scopes.push("solver_conditions"),
        crate::project::ANNOTATION_COMMAND => scopes.push("exports"),
        "physical_setup.edit" if data["display_only"] == true => scopes.push("geometry"),
        "geometry.precision.apply" =>
            scopes.extend(["geometry", "physics", "network", "design_checks", "metrics", "assessment", "exports"]),
        "pcb.features.replace" =>
        {
            scopes.extend(DESIGN);
            scopes.push("design_checks");
        }
        "dimension.smart.replace" =>
        {
            scopes.push("smart_dimensions");
            if !data["pcb_patch"].is_null()
            {
                scopes.extend(DESIGN);
                scopes.push("design_checks");
            }
        }
        "sketch.constraints.replace" =>
        {
            scopes.push("sketch_constraints");
            if data["geometry"].as_array().is_some_and(|rows| !rows.is_empty())
            {
                scopes.extend(DESIGN);
            }
        }
        "sketch.drawing.apply" =>
        {
            scopes.extend(DESIGN);
            scopes.push("sketch_constraints");
        }
        _ => scopes.extend(DESIGN),
    }
    scopes.into_iter().map(str::to_owned).collect()
}

fn edit_ids(value: &Value, ids: &mut BTreeSet<Uuid>)
{
    match value
    {
        Value::Object(fields) =>
        {
            if let Some(id) = fields.get("id").and_then(Value::as_str).and_then(|value| Uuid::parse_str(value).ok())
            {
                ids.insert(id);
            }
            for child in fields.values()
            {
                edit_ids(child, ids);
            }
        }
        Value::Array(items) =>
        {
            for child in items
            {
                edit_ids(child, ids);
            }
        }
        _ => (),
    }
}

fn seal(path: PathBuf, raw: &[u8]) -> Result<()>
{
    fs::create_dir_all(path.parent().expect("봉인 파일에는 상위 폴더가 필요합니다."))?;
    let mut file = fs::OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(raw)?;
    file.sync_all()?;
    Ok(())
}

pub(crate) fn publish_project_folder(source: &Path, target: &Path) -> Result<()>
{
    #[cfg(unix)]
    fs::create_dir(target)?;
    if let Err(error) = fs::rename(source, target)
    {
        #[cfg(unix)]
        let _ = fs::remove_dir(target);
        return Err(error.into());
    }
    Ok(())
}

/// @brief ZIP 리더가 중복 이름을 합치기 전에 원래 단일 디스크의 항목 수와 범위를 확인한다.
pub(crate) fn central_entry_count(raw: &[u8], allowed: std::ops::RangeInclusive<usize>) -> Result<usize>
{
    let start = raw.len().saturating_sub(u16::MAX as usize + 22);
    let trailer = raw[start..].windows(22).enumerate().rfind(|(index, entry)| {
        entry.starts_with(b"PK\x05\x06") && start + index + 22 + word(entry, 20) == raw.len()
    }).map(|(_, entry)| entry).ok_or(Error::Integrity("ZIP 중앙 디렉터리 끝 표지가 없습니다."))?;
    let count = word(trailer, 10);
    if word(trailer, 4) != 0 || word(trailer, 6) != 0 || word(trailer, 8) != count
        || !allowed.contains(&count)
    {
        return Err(Error::Resource("보존 ZIP의 항목 수 또는 분할 디스크 구성이 허용 범위를 벗어났습니다."));
    }
    Ok(count)
}

fn word(bytes: &[u8], offset: usize) -> usize
{
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]]) as usize
}

fn check_members(archive: &mut Archive) -> Result<BTreeSet<String>>
{
    let mut members = BTreeSet::new();
    let mut filesystem = BTreeSet::new();
    let mut directories = BTreeSet::new();
    for index in 0..archive.len()
    {
        let file = archive.by_index_raw(index).map_err(zip_error)?;
        let name = std::str::from_utf8(file.name_raw()).map_err(|_| Error::Schema("ZIP 파일 이름에 UTF-8이 필요합니다."))?;
        validate_path(name)?;
        if name != file.name() || file.is_dir() || file.is_symlink() || file.encrypted()
            || file.compression() != CompressionMethod::Stored || file.compressed_size() != file.size()
            || file.size() == 0 || file.size() > MAX_ZIP
            || file.unix_mode().is_some_and(|mode| !matches!(mode & 0o170000, 0 | 0o100000))
        {
            return Err(Error::Schema("보존 ZIP에는 압축하지 않은 일반 파일만 사용할 수 있습니다."));
        }
        let key: String = name.nfc().case_fold().collect();
        if !members.insert(name.to_owned()) || !filesystem.insert(key.clone()) || directories.contains(&key)
        {
            return Err(Error::Conflict("보존 ZIP에 중복된 파일 경로가 있습니다."));
        }
        for (end, _) in key.match_indices('/')
        {
            let parent = &key[..end];
            if filesystem.contains(parent)
            {
                return Err(Error::Conflict("보존 ZIP 파일 이름과 상위 디렉터리가 겹칩니다."));
            }
            directories.insert(parent.to_owned());
        }
    }
    Ok(members)
}

pub(crate) fn validate_path(name: &str) -> Result<()>
{
    if name.is_empty() || name.chars().count() > 640 || name.chars().any(|ch| ch < ' ' || "\\:<>\"|?*".contains(ch))
    {
        return Err(Error::Schema("보존 ZIP에는 정규 상대 파일 경로가 필요합니다."));
    }
    for part in name.split('/')
    {
        if matches!(part, "" | "." | "..") || part.ends_with(['.', ' ']) || part.chars().count() > 255
        {
            return Err(Error::Schema("보존 ZIP 파일 이름이 경로 계약을 벗어났습니다."));
        }
        let stem = part.split('.').next().expect("경로 구성에 이름이 필요합니다.").trim_end_matches(' ');
        let folded: String = stem.case_fold().collect();
        let device = ["com", "lpt"].iter().any(|prefix| {
            folded.strip_prefix(prefix).is_some_and(|tail| ["1","2","3","4","5","6","7","8","9","¹","²","³"].contains(&tail))
        });
        if device || matches!(folded.as_str(), "con" | "prn" | "aux" | "nul" | "conin$" | "conout$")
        {
            return Err(Error::Schema("Windows 예약 파일 이름이 포함됐습니다."));
        }
    }
    Ok(())
}

fn verify_files<'a>(archive: &mut Archive, files: &'a [Reference], names: &BTreeSet<String>,
    prefix: &str) -> Result<BTreeMap<&'a str, &'a Reference>>
{
    let mut declared = BTreeMap::new();
    let mut previous = "";
    let mut total = 0u64;
    for reference in files
    {
        let uri = reference.uri.as_str();
        if uri <= previous || (!uri.starts_with(prefix) && uri != INDEX) || !names.contains(uri)
        {
            return Err(Error::Integrity("ZIP 목록에 소유 경로, 순서 또는 선언과 다른 파일이 있습니다."));
        }
        previous = uri;
        total = total.checked_add(reference.bytes).filter(|size| *size <= MAX_ZIP)
            .ok_or(Error::Resource("ZIP 봉인 파일 합계가 64 MiB를 초과했습니다."))?;
        let bytes = member_bytes(archive, uri, reference.bytes)?;
        if bytes.len() as u64 != reference.bytes || sha256(&bytes) != reference.sha256
        {
            return Err(Error::Integrity("ZIP 파일의 길이 또는 봉인 해시가 다릅니다."));
        }
        declared.insert(uri, reference);
    }
    if !declared.contains_key(INDEX) || !names.contains(MANIFEST)
    {
        return Err(Error::Integrity("프로젝트 ZIP에 검토 매니페스트와 복원 색인이 필요합니다."));
    }
    Ok(declared)
}

fn verify_index(archive: &mut Archive, manifest: &Manifest, verified: &BTreeMap<&str, &Reference>, index: &Index) -> Result<Uuid>
{
    let project = &index.project;
    if index.schema != PROFILE || project.path != manifest.project_path || project.history.head_revision != manifest.revision_id
        || index.scope != archive_scope()
    {
        return Err(Error::Integrity("복원 색인의 소유자, 현재 개정 또는 범위가 다릅니다."));
    }
    verify_history(manifest, index)?;
    let mut sources = Sources::new(&project.path, verified, &index.omitted)?;
    let mut inspected_measurements = BTreeSet::new();
    let mut revisions = BTreeMap::new();
    for (id, reference) in &project.revisions
    {
        let expected = format!("{}/revisions/{id}/project.json", project.path);
        require_member(&expected, reference, verified)?;
        sources.included.insert(format!("workspace/{expected}"));
        let raw = member_bytes(archive, &format!("workspace/{expected}"), 24 * MIB)?;
        let document = canonical_object(&raw)?;
        if document["revision_id"] != json!(id) || document["project_id"] != json!(manifest.project_id)
        {
            return Err(Error::Integrity("ZIP 설계 원본의 프로젝트 또는 개정 ID가 다릅니다."));
        }
        let schema = document["schema_version"].as_str().filter(|schema| matches!(*schema,
            "rfad.project/0.1" | "rfad.project/0.2" | "rfad.project/0.3" | "rfad.project/0.4" | "rfad.project/0.5" | "rfad.project/0.6"))
            .ok_or(Error::Version("지원하지 않는 봉인 설계 원본 형식입니다."))?;
        let parents = serde_json::from_value(document["parent_revision_ids"].clone())?;
        let installation_hash = installation::hash(&document)?;
        revisions.insert(*id, RevisionMeta
        {
            schema: schema.to_owned(),
            content_hash: canonical_hash(&document)?,
            parents,
            installation_hash,
        });
        visit_document_sources(&document, &mut inspected_measurements, &mut |reference, read| {
            match sources.reference(&reference)?
            {
                Some(path) if read => Ok(Some(member_bytes(archive, &path, reference.bytes)?)),
                _ => Ok(None),
            }
        })?;
    }
    installation::verify_commands(archive, index, &revisions)?;
    let current = project.revisions.get(&manifest.revision_id).filter(|reference| **reference == project.current)
        .ok_or(Error::Integrity("색인의 현재 개정이 봉인 파일과 다릅니다."))?;
    if current.bytes == 0 || revisions[&manifest.revision_id].content_hash != manifest.content_hash
    {
        return Err(Error::Integrity("현재 개정의 정규 원본 해시가 다릅니다."));
    }
    let saved = project.revisions.iter().find_map(|(id, reference)| (*reference == project.saved).then_some(*id))
        .ok_or(Error::Integrity("저장 개정의 원본이 없습니다."))?;
    for (id, snapshot) in &index.snapshots
    {
        let revision: Uuid = serde_json::from_value(snapshot["revision_id"].clone())?;
        let meta = revisions.get(&revision).ok_or(Error::Integrity("스냅샷의 원본 개정이 없습니다."))?;
        let reference: Reference = serde_json::from_value(snapshot["artifact"].clone())?;
        let expected = format!("{}/snapshots/{revision}/{id}/project.json", project.path);
        require_member(&expected, &reference, verified)?;
        sources.included.insert(format!("workspace/{expected}"));
        if snapshot["snapshot_id"] != json!(id) || snapshot["project_id"] != json!(manifest.project_id)
            || snapshot["schema_version"] != meta.schema || snapshot["content_hash"] != meta.content_hash
            || snapshot["canonical_version"] != "rfad.canonical/1.0"
            || reference.sha256 != project.revisions[&revision].sha256
        {
            return Err(Error::Integrity("스냅샷과 원본 개정의 파일 또는 해시가 다릅니다."));
        }
    }
    let absent: Vec<_> = revisions.iter().flat_map(|(id, meta)| {
        meta.parents.iter().filter(|parent| !revisions.contains_key(parent))
            .map(move |parent| json!({"revision_id":id,"parent_revision_id":parent}))
    }).collect();
    if absent != index.unavailable_parents
    {
        return Err(Error::Integrity("원본에서 누락된 상위 개정 목록이 다릅니다."));
    }
    visit_command_sources(index.commands.values(), &mut |reference| sources.reference(&reference).map(|_| ()))?;
    if sources.included.len() != verified.len() || sources.missing.len() != index.omitted.len()
    {
        return Err(Error::Integrity("ZIP에 어디에서도 참조하지 않은 원문 파일이나 누락 기록이 있습니다."));
    }
    Ok(saved)
}

fn archive_scope() -> Value
{
    json!({"project_revisions":"preserved","active_workspace_identity":"original",
        "sessions_and_jobs":"omitted","external_worker_results":"omitted","execution_on_restore":false,
        "fabrication_and_measurement_acceptance":"not_established"})
}

struct Sources<'a>
{
    verified: &'a BTreeMap<&'a str, &'a Reference>,
    omitted: BTreeMap<&'a str, &'a Reference>,
    included: BTreeSet<String>,
    missing: BTreeSet<String>,
}

impl<'a> Sources<'a>
{
    fn new(path: &str, verified: &'a BTreeMap<&'a str, &'a Reference>, omissions: &'a [Omission]) -> Result<Self>
    {
        let mut omitted = BTreeMap::new();
        let prefix = format!("{path}/");
        for item in omissions
        {
            let reference = &item.reference;
            validate_path(&reference.uri)?;
            if omitted.insert(reference.uri.as_str(), reference).is_some()
                || !valid_digest(&reference.sha256) || !(1..=MAX_ZIP).contains(&reference.bytes)
                || verified.contains_key(format!("workspace/{}", reference.uri).as_str())
                || !matches!(item.reason.as_str(), "external_reference" | "source_missing" | "source_omitted")
                || reference.uri.starts_with(&prefix) == (item.reason == "external_reference")
            {
                return Err(Error::Integrity("누락 원문 사유, 소유 경로 또는 파일 목록이 다릅니다."));
            }
        }
        Ok(Self { verified, omitted, included:BTreeSet::from([INDEX.to_owned()]), missing:BTreeSet::new() })
    }

    fn reference(&mut self, reference: &Reference) -> Result<Option<String>>
    {
        validate_path(&reference.uri)?;
        let uri = format!("workspace/{}", reference.uri);
        if let Some(file) = self.verified.get(uri.as_str())
        {
            if file.bytes != reference.bytes || file.sha256 != reference.sha256
            {
                return Err(Error::Integrity("원본 개정에서 참조한 파일 해시가 ZIP과 다릅니다."));
            }
            self.included.insert(uri.clone());
            return Ok(Some(uri));
        }
        if self.omitted.get(reference.uri.as_str()) != Some(&reference)
        {
            return Err(Error::Integrity("등록 원문에 해당하는 파일과 누락 기록이 없습니다."));
        }
        self.missing.insert(reference.uri.clone());
        Ok(None)
    }

}

fn visit_document_sources(document: &Value, inspected: &mut BTreeSet<String>,
    retain: &mut impl FnMut(Reference, bool) -> Result<Option<Vec<u8>>>) -> Result<()>
{
    let measurements = &document["extensions"]["rfad.measurement"];
    for values in [&document["extensions"]["rfad.network-library"], &document["pcb"]["imports"], measurements]
    {
        visit_references(values, 0, &mut |reference| retain(reference, false).map(|_| ()))?;
    }
    for family in ["records", "alignments", "comparisons"]
    {
        for entry in measurements[family].as_array().into_iter().flatten()
        {
            let reference = embedded_reference(&entry["artifact"])?;
            if inspected.insert(reference.uri.clone())
            {
                if let Some(raw) = retain(reference, true)?
                {
                    visit_references(&serde_json::from_slice(&raw)?, 0, &mut |reference| retain(reference, false).map(|_| ()))?;
                }
            }
        }
    }
    Ok(())
}

fn visit_command_sources<'a>(commands: impl Iterator<Item = &'a Value>,
    retain: &mut impl FnMut(Reference) -> Result<()>) -> Result<()>
{
    for command in commands
    {
        visit_references(&command["host_calculation"], 0, retain)?;
        visit_references(&command["source_artifact_copies"], 0, retain)?;
    }
    Ok(())
}

fn visit_references(value: &Value, depth: usize, retain: &mut impl FnMut(Reference) -> Result<()>) -> Result<()>
{
    if depth > 64
    {
        return Err(Error::Resource("보존 ZIP의 원문 참조 중첩 상한을 초과했습니다."));
    }
    match value
    {
        Value::Object(map) if ["uri", "bytes", "sha256"].iter().all(|key| map.contains_key(*key)) =>
        {
            retain(embedded_reference(value)?)?;
        }
        Value::Object(map) =>
        {
            for child in map.values()
            {
                visit_references(child, depth + 1, retain)?;
            }
        }
        Value::Array(values) =>
        {
            for child in values
            {
                visit_references(child, depth + 1, retain)?;
            }
        }
        _ => (),
    }
    Ok(())
}

fn embedded_reference(value: &Value) -> Result<Reference>
{
    Ok(serde_json::from_value(json!({"uri":value["uri"],"bytes":value["bytes"],"sha256":value["sha256"]}))?)
}

fn verify_history(manifest: &Manifest, index: &Index) -> Result<()>
{
    let project = &index.project;
    if index.commands.len() > 2048 || index.snapshots.len() > 1024 || index.omitted.len() > MAX_FILES
        || project.history.undo.len() > 128 || project.history.redo.len() > 128
    {
        return Err(Error::Resource("ZIP의 개정 이력 또는 스냅샷 수가 상한을 넘었습니다."));
    }
    let mut linked = BTreeSet::new();
    for command in project.history.undo.iter().chain(&project.history.redo)
    {
        if !linked.insert(command) || !index.commands.contains_key(command)
        {
            return Err(Error::Integrity("취소와 다시 실행의 명령 참조가 누락되거나 중복되었습니다."));
        }
    }
    for command in index.commands.values()
    {
        let old: Uuid = serde_json::from_value(command["old_revision"].clone())?;
        let new: Uuid = serde_json::from_value(command["new_revision"].clone())?;
        let previous: Reference = serde_json::from_value(command["previous_artifact"].clone())?;
        if command["project_id"] != json!(manifest.project_id) || !project.revisions.contains_key(&new)
            || project.revisions.get(&old) != Some(&previous)
            || ["command", "inverse_command"].into_iter().any(|field| {
                !command[field]["type"].is_string() || !command[field]["payload"].is_object()
            })
        {
            return Err(Error::Integrity("보존 명령의 원본 개정, 소유자 또는 명령 형식이 다릅니다."));
        }
    }
    Ok(())
}

fn require_member(uri: &str, reference: &Reference, verified: &BTreeMap<&str, &Reference>) -> Result<()>
{
    let included = verified.get(format!("workspace/{uri}").as_str())
        .ok_or(Error::Integrity("보존 ZIP에 필수 개정 또는 스냅샷이 없습니다."))?;
    if reference.uri != uri || reference.bytes != included.bytes || reference.sha256 != included.sha256
    {
        return Err(Error::Integrity("복원 색인과 매니페스트의 파일 참조가 다릅니다."));
    }
    Ok(())
}

fn read_json(archive: &mut Archive, name: &str, limit: u64) -> Result<Value>
{
    canonical_object(&member_bytes(archive, name, limit)?)
}

fn canonical_object(raw: &[u8]) -> Result<Value>
{
    let value: Value = serde_json::from_slice(raw)?;
    if !value.is_object() || canonical_bytes(&value)? != raw
    {
        return Err(Error::Integrity("ZIP 메타데이터 또는 개정의 정규 JSON 바이트가 다릅니다."));
    }
    Ok(value)
}

fn member_bytes(archive: &mut Archive, name: &str, limit: u64) -> Result<Vec<u8>>
{
    let mut entry = archive.by_name(name).map_err(zip_error)?;
    if entry.size() == 0 || entry.size() > limit
    {
        return Err(Error::Resource("ZIP 멤버 크기가 선언한 상한을 초과했습니다."));
    }
    let mut raw = Vec::with_capacity(entry.size() as usize);
    entry.by_ref().take(limit + 1).read_to_end(&mut raw)?;
    if raw.len() as u64 != entry.size()
    {
        return Err(Error::Integrity("ZIP 멤버의 선언 길이와 실제 길이가 다릅니다."));
    }
    Ok(raw)
}

pub(crate) fn valid_digest(value: &str) -> bool
{
    value.len() == 64 && value.bytes().all(|ch| ch.is_ascii_digit() || matches!(ch, b'a'..=b'f'))
}

fn zip_error(_: zip::result::ZipError) -> Error
{
    Error::Integrity("ZIP 파일 구조 또는 압축 헤더를 확인할 수 없습니다.")
}

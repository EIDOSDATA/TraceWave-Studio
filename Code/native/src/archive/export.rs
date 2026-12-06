//! @brief 현재와 저장 개정, 편집 이력 및 등록 원문을 결정적 호환 ZIP으로 발행한다.

use super::*;
use crate::history::Direction;
use crate::pcb_selection::selection_payload;
use crate::project::{NETWORK_LIBRARY, NativeCommand, ReceiptRecord, editable_archive_hash};
use std::io::ErrorKind;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const MANIFEST_LIMIT: u64 = 256 * 1024;

/// @brief 발행 전에 개정과 포함 원문을 확인하고 검토 해시를 반환한다.
pub fn preview_project_archive(project: &Project, include_sources: bool) -> Result<Value>
{
    Ok(prepare(project, include_sources)?.review)
}

/// @brief 검토한 ZIP을 새 파일로 게시하고 실제 해시를 반환한다.
pub fn build_project_archive(project: &Project, include_sources: bool, review_hash: &str, output: &Path) -> Result<Value>
{
    let mut archive = prepare_for_build(project, include_sources, review_hash)?;
    publish_file(output, &archive.raw, false)?;
    archive.review["archive_sha256"] = json!(archive.sha256);
    Ok(archive.review)
}

pub(super) fn prepare_for_build(project: &Project, include_sources: bool, review_hash: &str) -> Result<Encoded>
{
    encode(check_review(project, include_sources, review_hash)?)
}

pub(super) fn check_review(project: &Project, include_sources: bool, review_hash: &str) -> Result<Prepared>
{
    let prepared = prepare(project, include_sources)?;
    if prepared.review["review_hash"] != review_hash
    {
        return Err(Error::Conflict("보존 ZIP의 현재 개정 또는 포함 범위가 달라졌습니다."));
    }
    Ok(prepared)
}

pub(super) fn publish_file(output: &Path, raw: &[u8], recover: bool) -> Result<()>
{
    let parent = output.parent().filter(|path| !path.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(raw)?;
    temporary.as_file().sync_all()?;
    match temporary.persist_noclobber(output)
    {
        Ok(_) => Ok(()),
        Err(error) if error.error.kind() == ErrorKind::AlreadyExists =>
        {
            if recover && fs::symlink_metadata(output)?.file_type().is_file()
                && read_limited(output, raw.len() as u64)? == raw
            {
                return Ok(());
            }
            Err(Error::Conflict("보존 ZIP을 게시할 경로에 이미 파일이 있습니다."))
        }
        Err(error) => Err(Error::Io(error.error)),
    }
}

pub(super) struct Encoded
{
    pub raw: Vec<u8>,
    pub review: Value,
    pub sha256: String,
}

pub(super) fn encode(prepared: Prepared) -> Result<Encoded>
{
    let mut raw = Vec::new();
    {
        let mut archive = ZipWriter::new(Cursor::new(&mut raw));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored).unix_permissions(0o644);
        archive.start_file(MANIFEST, options).map_err(zip_error)?;
        archive.write_all(&prepared.manifest)?;
        for (name, (_, raw)) in prepared.files.entries
        {
            archive.start_file(name, options).map_err(zip_error)?;
            archive.write_all(&raw)?;
        }
        archive.finish().map_err(zip_error)?;
    }
    if raw.len() as u64 != prepared.review["estimated_bytes"]
    {
        return Err(Error::Integrity("보존 ZIP의 실제 크기가 검토 값과 다릅니다."));
    }
    normalize_zip_version(&mut raw)?;
    let verified = verified_archive_bytes(raw)?;
    let sha256 = verified.summary["archive_sha256"].as_str()
        .ok_or(Error::Integrity("발행 ZIP의 검증 해시가 없습니다."))?.to_owned();
    Ok(Encoded { raw:verified.archive.into_inner().into_inner(), review:prepared.review, sha256 })
}

/// @brief 같은 RC10 검토에서 공개 ZIP의 2.0 헤더와 파일 해시를 유지한다.
pub(crate) fn normalize_zip_version(raw: &mut [u8]) -> Result<()>
{
    let mut archive = ZipArchive::new(Cursor::new(&*raw)).map_err(zip_error)?;
    let headers: Vec<_> = (0..archive.len()).map(|index| {
        let file = archive.by_index_raw(index).map_err(zip_error)?;
        Ok((file.header_start() as usize, file.central_header_start() as usize))
    }).collect::<Result<_>>()?;
    const VERSION: [u8; 2] = 20u16.to_le_bytes();
    for (local, central) in headers
    {
        raw[local + 4..local + 6].copy_from_slice(&VERSION);
        raw[central + 4] = VERSION[0];
        raw[central + 6..central + 8].copy_from_slice(&VERSION);
    }
    Ok(())
}

pub(super) struct Prepared
{
    manifest: Vec<u8>,
    files: Members,
    review: Value,
}

#[derive(Default)]
struct Members
{
    entries: BTreeMap<String, (Reference, Vec<u8>)>,
    bytes: u64,
}

impl Members
{
    fn insert(&mut self, reference: Reference, raw: Vec<u8>) -> Result<()>
    {
        validate_path(&reference.uri)?;
        if self.entries.contains_key(&reference.uri)
        {
            return Err(Error::Integrity("보존 ZIP의 파일 경로가 중복됩니다."));
        }
        if self.entries.len() >= MAX_FILES || self.bytes + reference.bytes > MAX_ZIP
        {
            return Err(Error::Resource("보존 ZIP의 파일 개수 또는 크기 상한을 초과했습니다."));
        }
        if raw.len() as u64 != reference.bytes || sha256(&raw) != reference.sha256
        {
            return Err(Error::Integrity("보존 ZIP에 담을 원본의 해시가 다릅니다."));
        }
        self.bytes += reference.bytes;
        self.entries.insert(reference.uri.clone(), (reference, raw));
        Ok(())
    }

    fn workspace(&mut self, mut reference: Reference, raw: Vec<u8>) -> Result<()>
    {
        reference.uri.insert_str(0, "workspace/");
        self.insert(reference, raw)
    }
}

fn prepare(project: &Project, include_sources: bool) -> Result<Prepared>
{
    let original = original_index(&project.root)?;
    let mut snapshots = BTreeMap::new();
    let mut commands = BTreeMap::new();
    let mut prior_omissions = BTreeMap::new();
    let path = match original
    {
        Some(index) =>
        {
            commands = index.commands;
            snapshots = index.snapshots;
            prior_omissions = index.omitted.into_iter().map(|item| (item.reference.uri.clone(), item)).collect();
            index.project.path
        }
        None => project.api_path()?,
    };
    validate_path(&path)?;
    commands.retain(|_, command| !["old_revision", "new_revision"].into_iter().any(|key|
        quarantined_revision(project, &command[key])));
    snapshots.retain(|_, snapshot| !quarantined_revision(project, &snapshot["revision_id"]));
    let mut files = Members::default();
    let mut revisions = BTreeMap::new();
    let mut parents = BTreeMap::new();
    for id in project.revision_ids()
    {
        let document = project.read_revision(id)?;
        let revision = project.revision(id)?;
        let reference = Reference { uri:format!("{path}/revisions/{id}/project.json"), bytes:revision.bytes, sha256:revision.sha256.clone() };
        files.workspace(reference.clone(), canonical_bytes(&document)?)?;
        revisions.insert(id, reference);
        parents.insert(id, serde_json::from_value::<Vec<Uuid>>(document["parent_revision_ids"].clone())?);
    }
    let history = append_commands(project, &revisions, &parents, &mut commands)?;
    for snapshot in project.snapshots()
    {
        let mut snapshot = snapshot.clone();
        let id: Uuid = serde_json::from_value(snapshot["snapshot_id"].clone())?;
        let revision: Uuid = serde_json::from_value(snapshot["revision_id"].clone())?;
        if project.revision_is_quarantined(revision)
        {
            continue;
        }
        let relative = format!("snapshots/{revision}/{id}/project.json");
        if snapshot["artifact"]["uri"] != relative
        {
            return Err(Error::Integrity("네이티브 스냅샷의 봉인 경로가 다릅니다."));
        }
        snapshot["artifact"]["uri"] = json!(format!("{path}/{relative}"));
        if snapshots.insert(id, snapshot).is_some()
        {
            return Err(Error::Conflict("스냅샷 식별자가 보존 이력과 중복됩니다."));
        }
    }
    for (id, snapshot) in &snapshots
    {
        let revision: Uuid = serde_json::from_value(snapshot["revision_id"].clone())?;
        let relative = format!("snapshots/{revision}/{id}/project.json");
        let reference = embedded_reference(&snapshot["artifact"])?;
        if reference.uri != format!("{path}/{relative}")
        {
            return Err(Error::Integrity("보존 스냅샷의 원래 경로가 다릅니다."));
        }
        let raw = read_limited(&project.root.join(relative), reference.bytes.min(24 * MIB))?;
        files.workspace(reference, raw)?;
    }
    let mut inspected = BTreeSet::new();
    let mut registered = RegisteredSources {
        project, files:&mut files, omitted:BTreeMap::new(), prior:&prior_omissions,
        prefix:format!("{path}/"), include_sources,
    };
    let mut retain = |reference, read| registered.retain(reference, read);
    for id in revisions.keys()
    {
        visit_document_sources(&project.read_revision(*id)?, &mut inspected, &mut retain)?;
    }
    visit_command_sources(commands.values(), &mut |reference| retain(reference, false).map(|_| ()))?;
    let omitted = registered.omitted.into_values().collect();
    let unavailable_parents = parents.iter().flat_map(|(id, links)| {
        links.iter().filter(|parent| !revisions.contains_key(parent))
            .map(move |parent| json!({"revision_id":id,"parent_revision_id":parent}))
    }).collect();
    let index = Index {
        schema:PROFILE.to_owned(),
        project:ProjectRecord {
            path:path.clone(), current:revisions[&project.head()].clone(), saved:revisions[&project.saved_revision()].clone(),
            revisions, history,
        },
        commands, snapshots, omitted, unavailable_parents, scope:archive_scope(),
    };
    let index_raw = canonical_bytes(&serde_json::to_value(&index)?)?;
    if index_raw.len() as u64 > MAX_INDEX
    {
        return Err(Error::Resource("복원 색인의 크기가 4 MiB를 초과했습니다."));
    }
    files.insert(Reference { uri:INDEX.to_owned(), bytes:index_raw.len() as u64, sha256:sha256(&index_raw) }, index_raw)?;
    let manifest = Manifest {
        schema:PROFILE.to_owned(), project_id:project.id(), project_path:path, revision_id:project.head(),
        content_hash:canonical_hash(&project.read_revision(project.head())?)?,
        files:files.entries.values().map(|(reference, _)| reference.clone()).collect(),
        limitations:LIMITATIONS.iter().map(|text| (*text).to_owned()).collect(),
    };
    verify_history(&manifest, &index)?;
    let plan = serde_json::to_value(&manifest)?;
    let raw = canonical_bytes(&plan)?;
    let zip_bytes = 22 + raw.len() as u64 + files.bytes + 76 + 2 * MANIFEST.len() as u64
        + files.entries.keys().map(|uri| 76 + 2 * uri.len() as u64).sum::<u64>();
    if raw.len() as u64 > MANIFEST_LIMIT || zip_bytes > MAX_ZIP
    {
        return Err(Error::Resource("매니페스트 또는 보존 ZIP의 전체 크기가 상한을 초과했습니다."));
    }
    let review = json!({
        "profile":PROFILE,"project_id":project.id(),"revision_id":project.head(),
        "content_hash":manifest.content_hash,"review_hash":canonical_hash(&json!({"manifest":plan,"include_sources":include_sources}))?,
        "estimated_bytes":zip_bytes,"missing_count":index.omitted.len(),"limitations":manifest.limitations,
        "omitted_preview":index.omitted.iter().take(16).collect::<Vec<_>>(),
        "files":manifest.files.iter().take(32).collect::<Vec<_>>(),"file_count":manifest.files.len()+1,
    });
    Ok(Prepared {manifest:raw, files, review})
}

fn quarantined_revision(project: &Project, value: &Value) -> bool
{
    value.as_str().and_then(|value| Uuid::parse_str(value).ok())
        .is_some_and(|id| project.revision_is_quarantined(id))
}

struct RegisteredSources<'a>
{
    project: &'a Project,
    files: &'a mut Members,
    omitted: BTreeMap<String, Omission>,
    prior: &'a BTreeMap<String, Omission>,
    prefix: String,
    include_sources: bool,
}

impl RegisteredSources<'_>
{
    fn retain(&mut self, reference: Reference, read: bool) -> Result<Option<Vec<u8>>>
    {
        validate_path(&reference.uri)?;
        if !valid_digest(&reference.sha256) || !(1..=MAX_ZIP).contains(&reference.bytes)
        {
            return Err(Error::Integrity("등록 원문의 크기 또는 SHA-256이 올바르지 않습니다."));
        }
        if let Some((included, raw)) = self.files.entries.get(&format!("workspace/{}", reference.uri))
        {
            if included.bytes != reference.bytes || included.sha256 != reference.sha256
            {
                return Err(Error::Integrity("같은 등록 원문에 다른 봉인 참조가 있습니다."));
            }
            return Ok(read.then(|| raw.clone()));
        }
        if let Some(previous) = self.omitted.get(&reference.uri)
        {
            if previous.reference != reference
            {
                return Err(Error::Integrity("같은 누락 원문에 다른 봉인 참조가 있습니다."));
            }
            return Ok(None);
        }
        let reason = if !reference.uri.starts_with(&self.prefix)
        {
            "external_reference"
        }
        else if !self.include_sources
        {
            "source_omitted"
        }
        else
        {
            match self.project.read_artifact_reference(&serde_json::to_value(&reference)?, MAX_ZIP)
            {
                Ok(raw) =>
                {
                    let copied = read.then(|| raw.clone());
                    self.files.workspace(reference, raw)?;
                    return Ok(copied);
                }
                Err(Error::Io(error)) if error.kind() == ErrorKind::NotFound =>
                    self.prior.get(&reference.uri).map_or("source_missing", |item| item.reason.as_str()),
                Err(error) => return Err(error),
            }
        };
        if self.omitted.len() >= MAX_FILES
        {
            return Err(Error::Resource("누락 원문 목록이 상한을 초과했습니다."));
        }
        self.omitted.insert(reference.uri.clone(), Omission { reference, reason:reason.to_owned() });
        Ok(None)
    }
}

fn append_commands(project: &Project, revisions: &BTreeMap<Uuid, Reference>, parents: &BTreeMap<Uuid, Vec<Uuid>>,
    commands: &mut BTreeMap<Uuid, Value>) -> Result<ArchiveHistory>
{
    let mut command_by_revision = BTreeMap::new();
    let archived_ids: Vec<_> = commands.keys().copied().collect();
    for (id, command) in commands.iter()
    {
        command_by_revision.insert(serde_json::from_value::<Uuid>(command["new_revision"].clone())?, *id);
    }
    let native: BTreeMap<_, _> = project.edit_receipts().map(|record| (record.command_id, record)).collect();
    for (id, record) in &native
    {
        if commands.contains_key(id) || command_by_revision.insert(record.receipt.new_revision, *id).is_some()
        {
            return Err(Error::Conflict("편집 명령이나 결과 개정이 보존 이력과 중복됩니다."));
        }
    }
    for (id, record) in &native
    {
        let after = record.receipt.new_revision;
        let before = edit_parent(parents, after)?;
        let (mut forward, inverse, history_action) = if let Some(action) = &record.history_action
        {
            let target = action.target_command.or_else(|| command_by_revision.get(&action.target_revision).copied())
                .ok_or(Error::Integrity("취소 또는 다시 실행의 원 명령이 없습니다."))?;
            let (redo, undo) = match commands.get(&target)
            {
                Some(source) => (source["command"].clone(), source["inverse_command"].clone()),
                None => native_commands(project, parents, native.get(&target)
                    .ok_or(Error::Integrity("취소 또는 다시 실행의 원 개정이 없습니다."))?)?,
            };
            let (name, forward, inverse) = match action.direction
            {
                Direction::Undo => ("undo", undo, redo),
                Direction::Redo => ("redo", redo, undo),
            };
            (forward, inverse, Some(json!({"direction":name,"target_command_id":target})))
        }
        else
        {
            match native_commands(project, parents, record)
            {
                Ok((forward, inverse)) => (forward, inverse, None),
                Err(Error::Unsupported(_)) => recover_archived_action(project, before, after, commands, &archived_ids)?,
                Err(error) => return Err(error),
            }
        };
        forward["command_id"] = json!(id);
        let mut inverse = inverse;
        inverse.as_object_mut().ok_or(Error::Integrity("보존 역명령의 형식이 다릅니다."))?.remove("command_id");
        let mut command = json!({
            "project_id":project.id(),"old_revision":before,"new_revision":after,"previous_artifact":revisions[&before],
            "command":forward,"inverse_command":inverse,
        });
        if let Some(NativeCommand::NetworkImport {engine, ..} | NativeCommand::NetworkAssessment {engine, ..}) = &record.native_command
        {
            command["host_calculation"] = engine.clone();
        }
        if let Some(NativeCommand::Measurement {metadata, ..}) = &record.native_command
        {
            command["measurement"] = metadata.clone();
        }
        if let Some(NativeCommand::SweepSelection {copies}) = &record.native_command
        {
            command["source_artifact_copies"] = copies.clone();
        }
        if let Some(NativeCommand::PcbImport {upload_id,review_hash,mapping,acknowledged_losses,reason}) = &record.native_command
        {
            command["pcb_import"] = json!({"upload_id":upload_id,"review_hash":review_hash,"mapping":mapping,
                "acknowledged_losses":acknowledged_losses,"reason":reason});
        }
        if let Some(NativeCommand::Precision {editor,..}) = &record.native_command
        {
            command["precision_editor"] = editor.clone();
        }
        if let Some(NativeCommand::PcbFeatures {editor,..}) = &record.native_command
        {
            command["pcb_editor"] = editor.clone();
        }
        if let Some(NativeCommand::TargetEditor {metadata,..}) = &record.native_command
        {
            command["target_editor"] = metadata.clone();
        }
        if let Some(NativeCommand::Design {design_rules_editor:Some(editor),..}) = &record.native_command
        {
            command["design_rules_editor"] = json!({"selection":editor["selection"],"operation":editor["operation"],"reason":editor["reason"]});
        }
        if let Some(NativeCommand::Template {schema_migration:Some(migration),..} |
            NativeCommand::Metadata {schema_migration:Some(migration),..} |
            NativeCommand::Parameter {schema_migration:Some(migration),..} |
            NativeCommand::Design {schema_migration:Some(migration),..} |
            NativeCommand::Precision {schema_migration:Some(migration),..} |
            NativeCommand::TargetEditor {schema_migration:Some(migration),..} |
            NativeCommand::PcbFeatures {schema_migration:Some(migration),..}) = &record.native_command
        {
            command["schema_migration"] = migration.clone();
        }
        if let Some(action) = history_action
        {
            command["history_action"] = action;
        }
        commands.insert(*id, command);
    }
    let ids = |entries: &std::collections::VecDeque<Edit>| {
        entries.iter().map(|edit| {
            edit.command_id.or_else(|| command_by_revision.get(&edit.after).copied())
                .ok_or(Error::Integrity("편집 이력이 참조하는 보존 명령이 없습니다."))
        }).collect::<Result<Vec<_>>>()
    };
    let history = project.edit_history();
    Ok(ArchiveHistory { undo:ids(&history.undo)?, redo:ids(&history.redo)?, head_revision:project.head() })
}

fn edit_parent(parents: &BTreeMap<Uuid, Vec<Uuid>>, id: Uuid) -> Result<Uuid>
{
    parents.get(&id).and_then(|linked| {
        match linked.as_slice()
        {
            [parent] if parents.contains_key(parent) => Some(*parent),
            _ => None,
        }
    }).ok_or(Error::Integrity("보존할 편집 개정의 기준 원본이 없습니다."))
}

fn native_commands(project: &Project, parents: &BTreeMap<Uuid, Vec<Uuid>>, record: &ReceiptRecord)
    -> Result<(Value, Value)>
{
    if let Some(NativeCommand::Parameter {forward,inverse,..} | NativeCommand::Design {forward,inverse,..}
        | NativeCommand::TargetEditor {forward,inverse,..}) = &record.native_command
    {
        let new = record.receipt.new_revision;
        let before = project.read_revision(edit_parent(parents,new)?)?;
        let after = project.read_revision(new)?;
        let (expected, mut reopened) = if matches!(record.native_command, Some(NativeCommand::Parameter {..}))
        {
            (crate::project::apply_parameter_archive(&before, forward)?, crate::project::apply_parameter_archive(&after, inverse)?)
        }
        else
        {
            (crate::project::apply_design_archive(&before, forward, &after)?, crate::project::apply_design_archive(&after, inverse, &before)?)
        };
        reopened["schema_version"] = before["schema_version"].clone();
        if editable_archive_hash(&expected)? != editable_archive_hash(&after)?
            || editable_archive_hash(&reopened)? != editable_archive_hash(&before)?
        {
            return Err(Error::Integrity("보존한 설계 원명령과 역명령의 개정이 다릅니다."));
        }
        return Ok((forward.clone(),inverse.clone()));
    }
    if let Some(NativeCommand::Metadata {kind,..}) = &record.native_command
    {
        let new = record.receipt.new_revision;
        let before = project.read_revision(edit_parent(parents,new)?)?;
        let after = project.read_revision(new)?;
        return crate::project::metadata_archive_commands(&before,&after,*kind);
    }
    if let Some(NativeCommand::Template {instance,..}) = &record.native_command
    {
        let new = record.receipt.new_revision;
        let before = project.read_revision(edit_parent(parents,new)?)?;
        let after = project.read_revision(new)?;
        return crate::project::template::archive_commands(&before,&after,*instance);
    }
    if let Some(NativeCommand::Precision {forward,inverse,..}) = &record.native_command
    {
        let new = record.receipt.new_revision;
        let before = project.read_revision(edit_parent(parents,new)?)?;
        let after = project.read_revision(new)?;
        crate::project::precision::archive_commands(&before,&after,forward,inverse)?;
        return Ok((forward.clone(),inverse.clone()));
    }
    if let Some(NativeCommand::PcbFeatures {forward,inverse,..}) = &record.native_command
    {
        let new = record.receipt.new_revision;
        let before = project.read_revision(edit_parent(parents,new)?)?;
        let after = project.read_revision(new)?;
        return crate::project::pcb_features::archive_commands(&before,&after,forward,inverse);
    }
    if let Some(NativeCommand::PcbImport {reason,..}) = &record.native_command
    {
        let new = record.receipt.new_revision;
        let before = project.read_revision(edit_parent(parents,new)?)?;
        let after = project.read_revision(new)?;
        return crate::project::archive_pcb_import_commands(&before,&after,reason);
    }
    if matches!(record.native_command,Some(NativeCommand::DrawingAnnotations))
    {
        let new = record.receipt.new_revision;
        let before = project.read_revision(edit_parent(parents,new)?)?;
        let after = project.read_revision(new)?;
        return crate::project::drawing_annotation_archive_commands(&before,&after);
    }
    if matches!(record.native_command, Some(NativeCommand::SweepSelection { .. }))
    {
        let new = record.receipt.new_revision;
        let before = project.read_revision(edit_parent(parents,new)?)?;
        let after = project.read_revision(new)?;
        return crate::project::selection_archive_commands(&before,&after);
    }
    if matches!(record.native_command, Some(NativeCommand::Measurement { .. }))
    {
        let new = record.receipt.new_revision;
        let before = project.read_revision(edit_parent(parents, new)?)?;
        let after = project.read_revision(new)?;
        return crate::project::measurement_archive_commands(&before, &after);
    }
    if matches!(record.native_command, Some(NativeCommand::NetworkImport { .. } | NativeCommand::NetworkAssessment { .. }))
    {
        let new = record.receipt.new_revision;
        let mut before = project.read_revision(edit_parent(parents, new)?)?;
        let after = project.read_revision(new)?;
        let old = before["extensions"][NETWORK_LIBRARY].clone();
        let new = &after["extensions"][NETWORK_LIBRARY];
        before["extensions"][NETWORK_LIBRARY] = new.clone();
        if editable_archive_hash(&before)? != editable_archive_hash(&after)?
        {
            return Err(Error::Integrity("복소 자료 등록과 무관한 변경이 보존 원본에 있습니다."));
        }
        return Ok((json!({"type":"network.library.replace","payload":{"expected_hash":canonical_hash(&old)?,"replacement":new}}),
            json!({"type":"network.library.replace","payload":{"expected_hash":canonical_hash(new)?,"replacement":old}})));
    }
    if matches!(record.native_command, Some(NativeCommand::PhysicalSetup { .. }))
    {
        let new = record.receipt.new_revision;
        let before = project.read_revision(edit_parent(parents, new)?)?;
        let after = project.read_revision(new)?;
        let display_only = record.receipt.invalidation_set.as_ref().is_some_and(|scopes| scopes.len() == 2);
        return crate::physical_setup::archive_commands(&before, &after, &record.receipt.changed_ids, display_only);
    }
    if matches!(record.native_command, Some(NativeCommand::PcbSelection))
    {
        let new = record.receipt.new_revision;
        let mut before = project.read_revision(edit_parent(parents, new)?)?;
        let after = project.read_revision(new)?;
        let inverse = selection_payload(&before);
        let forward = selection_payload(&after);
        for collection in ["materials", "stackup", "ports"]
        {
            before[collection] = after[collection].clone();
        }
        crate::pcb_selection::replace_selection(&mut before, &forward["selection"])?;
        if editable_archive_hash(&before)? != editable_archive_hash(&after)?
        {
            return Err(Error::Integrity("PCB 적층 선택과 무관한 변경이 보존 원본에 있습니다."));
        }
        return Ok((json!({"type":"pcb_stackup.apply","payload":forward}), json!({"type":"pcb_stackup.apply","payload":inverse})));
    }
    let [geometry] = record.receipt.changed_ids.as_slice() else
    {
        return Err(Error::Unsupported("이 편집 영수증에서 원래 작업을 확인할 수 없습니다."));
    };
    let id = geometry.to_string();
    let new_revision = record.receipt.new_revision;
    let mut before = project.read_revision(edit_parent(parents, new_revision)?)?;
    let after = project.read_revision(new_revision)?;
    let old_position = geometry_position(&before, &id)?;
    let new_position = geometry_position(&after, &id)?;
    let original = before["geometry"][old_position].clone();
    let moved = &after["geometry"][new_position];
    before["geometry"][old_position] = moved.clone();
    if editable_archive_hash(&before)? != editable_archive_hash(&after)?
    {
        return Err(Error::Unsupported("이전 편집의 변경에 도체 이외의 원본이 있습니다."));
    }
    Ok((json!({"type":"geometry.set","payload":{"geometry":moved}}),
        json!({"type":"geometry.set","payload":{"geometry":original}})))
}

fn geometry_position(document: &Value, id: &str) -> Result<usize>
{
    document["geometry"].as_array().and_then(|values| values.iter().position(|value| value["id"] == id))
        .ok_or(Error::Unsupported("이전 편집에 독립 도체 위치가 없습니다."))
}

fn recover_archived_action(project: &Project, before: Uuid, after: Uuid, commands: &BTreeMap<Uuid, Value>,
    archived_ids: &[Uuid]) -> Result<(Value, Value, Option<Value>)>
{
    let before = editable_archive_hash(&project.read_revision(before)?)?;
    let after = editable_archive_hash(&project.read_revision(after)?)?;
    let mut found = None;
    for id in archived_ids
    {
        let entry = &commands[id];
        let old: Uuid = serde_json::from_value(entry["old_revision"].clone())?;
        let new: Uuid = serde_json::from_value(entry["new_revision"].clone())?;
        let old = editable_archive_hash(&project.read_revision(old)?)?;
        let new = editable_archive_hash(&project.read_revision(new)?)?;
        let (direction, forward, inverse) = if old == before && new == after
        {
            ("redo", "command", "inverse_command")
        }
        else if new == before && old == after
        {
            ("undo", "inverse_command", "command")
        }
        else
        {
            continue;
        };
        if found.is_some()
        {
            return Err(Error::Unsupported("이전 편집과 일치하는 보존 명령이 여러 개입니다."));
        }
        found = Some((entry[forward].clone(), entry[inverse].clone(), Some(json!({"direction":direction,"target_command_id":id}))));
    }
    found.ok_or(Error::Unsupported("이전 편집과 일치하는 보존 명령을 찾을 수 없습니다."))
}

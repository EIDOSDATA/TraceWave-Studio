//! @brief 봉인한 연구 정의·스냅샷과 입력 개정을 읽기 전용으로 대조한다.

use super::*;
use crate::canonical::sha256;
use crate::canonical_bytes;
use crate::project::read_limited;
use std::{fs, io};

/// @brief 경로의 각 단계에서 링크를 거부하고 고정된 파일의 크기와 해시를 확인한다.
fn read_file(root: &Path, relative: &str, reference: &Value, limit: u64) -> Result<Vec<u8>>
{
    let expected = reference["bytes"].as_u64().filter(|size| (1..=limit).contains(size))
        .ok_or(Error::Integrity("연구 원문의 등록 크기가 올바르지 않습니다."))?;
    let mut path = root.to_path_buf();
    let mut parts = relative.split('/').peekable();
    while let Some(part) = parts.next()
    {
        path.push(part);
        let kind = fs::symlink_metadata(&path)?.file_type();
        if (parts.peek().is_some() && !kind.is_dir()) || (parts.peek().is_none() && !kind.is_file())
            || path.canonicalize()? != path
        {
            return Err(Error::Integrity("연구 원문이 원래 보존 위치와 다릅니다."));
        }
    }
    let raw = read_limited(&path, expected).map_err(|error| match error
    {
        Error::Resource(_) => Error::Integrity("연구 원문이 등록된 길이를 넘었습니다."),
        error => error,
    })?;
    if raw.len() as u64 != expected || reference["sha256"] != sha256(&raw)
    {
        return Err(Error::Integrity("연구 원문과 등록된 크기 또는 해시가 다릅니다."));
    }
    Ok(raw)
}

/// @brief 사본의 현재 폴더명과 무관하게 최초의 프로젝트 이름 한 요소만 허용한다.
fn owner_prefix(reference: &Value, id: Uuid, sweep: bool) -> Result<String>
{
    let uri = reference["uri"].as_str().unwrap_or_default();
    crate::archive::validate_path(uri).map_err(|_| Error::Integrity("연구 정의의 보존 경로가 올바르지 않습니다."))?;
    let owner = uri.split('/').nth(1).unwrap_or_default();
    let prefix = format!("projects/{owner}");
    let folder = if sweep { "sweeps" } else { "solver-artifacts" };
    if uri != format!("{prefix}/{folder}/{id}/definition.json")
    {
        return Err(Error::Integrity("연구의 등록 ID와 정의 파일 경로가 다릅니다."));
    }
    Ok(prefix)
}

/// @brief 전계 연구는 기존 계산의 기준 스냅샷을 재사용하므로 현재 편집 개정과 구별한다.
fn snapshot(root: &Path, header: &DesktopProjectHeader, state: &State, origin: &Value, prefix: &str) -> Result<()>
{
    let revision = identity(&origin["revision_id"])?;
    let id = identity(&origin["snapshot_id"])?;
    let artifact = &origin["artifact"];
    let uri = format!("snapshots/{revision}/{id}/project.json");
    if origin["project_id"] != json!(header.project_id) || state.quarantined_revisions.contains(&revision)
        || (artifact["uri"] != uri && artifact["uri"] != format!("{prefix}/{uri}"))
    {
        return Err(Error::Integrity("연구 기준의 소유 프로젝트, 개정 또는 스냅샷 경로가 다릅니다."));
    }
    let document = header.read_document(root, revision)?;
    let registered = &header.revisions[&revision];
    if origin["content_hash"] != canonical_hash(&document)? || origin["schema_version"] != document["schema_version"]
        || artifact["bytes"] != registered.bytes || artifact["sha256"] != registered.sha256
    {
        return Err(Error::Integrity("연구 기준과 원래 입력 개정의 크기 또는 해시가 다릅니다."));
    }
    read_file(root, &uri, artifact, registered.bytes)?;
    Ok(())
}

/// @brief 봉인한 후보 참조와 등록 당시의 사양을 대조한다. 계산 결과의 수용 여부는 판단하지 않는다.
fn matches_entry(kind: &str, entry: &Value, definition: &Value) -> bool
{
    if definition["snapshot"] != entry["snapshot"] || definition["specification"]["name"] != entry["name"]
    {
        return false;
    }
    if kind == "sweep"
    {
        return definition["schema"] == "rfad.design-sweep-definition/0.1"
            && definition["candidate_count"] == entry["count"]
            && definition["specification"]["type"].as_str() == Some(entry["kind"].as_str().unwrap_or("circuit_sweep"))
            && definition["review_hash"].as_str().is_some_and(valid_digest);
    }
    if definition["specification"] != entry["specification"] || definition["runtime_identity"] != entry["runtime_identity"]
    {
        return false;
    }
    let Some(cases) = entry["cases"].as_array().filter(|cases| !cases.is_empty()) else
    {
        return false;
    };
    if kind == "adaptive"
    {
        return definition["schema"] == "rfad.field-study-definition/0.1"
            && definition["initial_plan"] == cases[0]["analysis_plan"]
            && definition["specification"]["field_adaptive"]["baseline_reused"].is_boolean();
    }
    definition["schema"] == "rfad.project-study-definition/0.1"
        && definition["plans"] == json!(cases.iter().map(|row| &row["analysis_plan"]).collect::<Vec<_>>())
}

/// @brief 기준 파일이 빠진 경우와 내용이 달라진 경우를 구분한다.
pub(super) fn verify(root: &Path, header: &DesktopProjectHeader, state: &State, id: Uuid, kind: &str, entry: &Value) -> Result<Value>
{
    let original = &entry["definition"];
    let prefix = owner_prefix(original, id, kind == "sweep")?;
    let root = root.canonicalize()?;
    let limit = if kind == "sweep" { 512 * 1024 } else { 256 * 1024 };
    let raw = read_file(&root, original["uri"].as_str().unwrap_or_default(), original, limit).and_then(|bytes|
    {
        snapshot(&root, header, state, &entry["snapshot"], &prefix)?;
        Ok(bytes)
    }).map_err(|error| match error
    {
        Error::Io(error) if error.kind() == io::ErrorKind::NotFound => Error::MissingArtifact("연구 정의 또는 기준 원문이 없습니다."),
        error => error,
    })?;
    let definition = crate::protocol::unique_json(&raw).map_err(|_| Error::Integrity("연구 정의 원문을 읽을 수 없습니다."))?;
    if canonical_bytes(&definition)? != raw || definition["study_id"] != json!(id) || !matches_entry(kind, entry, &definition)
    {
        return Err(Error::Integrity("봉인한 연구 정의와 접수한 사양 또는 기준이 다릅니다."));
    }
    Ok(definition)
}

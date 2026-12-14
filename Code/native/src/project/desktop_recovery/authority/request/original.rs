//! @brief 연구와 RF 캠페인에서 공통으로 쓰는 봉인 원문과 설계 개정의 읽기 전용 대조다.

use super::{DesktopProjectHeader, Error, Path, Result, State, Uuid, Value, json};
use crate::canonical::sha256;
use crate::canonical_hash;
use crate::project::read_limited;
use std::fs;

/// @brief 보존된 개정·스냅샷·판정의 식별자를 정규 UUID로 한정한다.
pub(super) fn identity(value: &Value) -> Result<Uuid>
{
    value.as_str().and_then(|text| Uuid::parse_str(text).ok().filter(|id| id.to_string() == text))
        .ok_or(Error::Integrity("보존 기록의 식별자가 올바르지 않습니다."))
}

/// @brief 경로의 각 단계에서 링크를 거부하고 고정된 파일의 크기와 해시를 확인한다.
pub(super) fn read_file(root: &Path, relative: &str, reference: &Value, limit: u64) -> Result<Vec<u8>>
{
    let expected = reference["bytes"].as_u64().filter(|size| (1..=limit).contains(size))
        .ok_or(Error::Integrity("봉인 원문의 등록 크기가 올바르지 않습니다."))?;
    let mut path = root.to_path_buf();
    let mut parts = relative.split('/').peekable();
    while let Some(part) = parts.next()
    {
        path.push(part);
        let kind = fs::symlink_metadata(&path)?.file_type();
        if (parts.peek().is_some() && !kind.is_dir()) || (parts.peek().is_none() && !kind.is_file())
            || path.canonicalize()? != path
        {
            return Err(Error::Integrity("봉인 원문이 원래 보존 위치와 다릅니다."));
        }
    }
    let raw = read_limited(&path, expected).map_err(|error| match error
    {
        Error::Resource(_) => Error::Integrity("봉인 원문이 등록된 길이를 넘었습니다."),
        error => error,
    })?;
    if raw.len() as u64 != expected || reference["sha256"] != sha256(&raw)
    {
        return Err(Error::Integrity("봉인 원문과 등록된 크기 또는 해시가 다릅니다."));
    }
    Ok(raw)
}

/// @brief 등록 시 고정한 입력 개정을 현재 편집 개정과 구별해 원문을 확인한다.
pub(super) fn snapshot(root: &Path, header: &DesktopProjectHeader, state: &State, origin: &Value, prefix: &str) -> Result<()>
{
    let revision = identity(&origin["revision_id"])?;
    let id = identity(&origin["snapshot_id"])?;
    let artifact = &origin["artifact"];
    let uri = format!("snapshots/{revision}/{id}/project.json");
    if origin["project_id"] != json!(header.project_id) || state.quarantined_revisions.contains(&revision)
        || (artifact["uri"] != uri && artifact["uri"] != format!("{prefix}/{uri}"))
    {
        return Err(Error::Integrity("등록 기준의 소유 프로젝트, 개정 또는 스냅샷 경로가 다릅니다."));
    }
    let document = header.read_document(root, revision)?;
    let registered = &header.revisions[&revision];
    if origin["content_hash"] != canonical_hash(&document)? || origin["schema_version"] != document["schema_version"]
        || artifact["bytes"] != registered.bytes || artifact["sha256"] != registered.sha256
    {
        return Err(Error::Integrity("등록 기준과 원래 입력 개정의 크기 또는 해시가 다릅니다."));
    }
    read_file(root, &uri, artifact, registered.bytes)?;
    Ok(())
}

//! @brief 발행 당시의 봉인 ZIP에서만 실제 복사 범위와 등록 근거를 다시 대조한다.

use super::*;
use std::io::Cursor;
use zip::{CompressionMethod, ZipArchive};

#[cfg(test)]
mod tests;

type Package<'a> = ZipArchive<Cursor<&'a [u8]>>;

impl PreparedPackageCopy
{
    /// @brief 발행 기록의 길이와 해시를 통과한 사본에서 현재 작업 폴더와 독립적으로 전달 범위를 확인한다.
    #[doc(hidden)]
    pub fn into_verified_scope(self, kind: DesktopPackageKind) -> Result<Value>
    {
        match kind
        {
            DesktopPackageKind::Archive => crate::archive::verified_archive_scope(self.raw),
            DesktopPackageKind::Handoff => handoff_scope(&self.raw),
        }
    }
}

/// @brief 메모리에 보관한 비압축 파일만 상한 안에서 읽는다.
fn read_member(zip: &mut Package<'_>, name: &str, limit: u64) -> Result<Vec<u8>>
{
    let mut entry = zip.by_name(name).map_err(|_| Error::Integrity("인계 필수 파일이 없습니다."))?;
    let size = entry.size();
    if size == 0 || size > limit || entry.compression() != CompressionMethod::Stored || entry.compressed_size() != size
    {
        return Err(Error::Integrity("인계 파일의 저장 방식 또는 길이가 다릅니다."));
    }
    let mut raw = Vec::with_capacity(size as usize);
    entry.by_ref().take(size + 1).read_to_end(&mut raw)
        .map_err(|_| Error::Integrity("인계 파일의 원래 바이트를 읽을 수 없습니다."))?;
    if raw.len() as u64 != size
    {
        return Err(Error::Integrity("인계 파일의 실제 길이가 다릅니다."));
    }
    Ok(raw)
}

/// @brief 중복 키나 정규화되지 않은 내용으로 보존 범위를 추정하지 않는다.
fn read_object(zip: &mut Package<'_>, name: &str, limit: u64) -> Result<Value>
{
    let raw = read_member(zip, name, limit)?;
    let value: Value = serde_json::from_slice(&raw)?;
    if !value.is_object() || canonical_bytes(&value)? != raw
    {
        return Err(Error::Integrity("인계 목록 또는 보고서의 정규 JSON이 다릅니다."));
    }
    Ok(value)
}

/// @brief 발행과 동일한 원문 포함 규칙으로 보고서의 각 근거와 실제로 필요한 파일을 복원한다.
fn verify_items(report: &Value, snapshot: &Value, owner: &str, members: &mut Members) -> Result<()>
{
    let revision = original_id(&snapshot["revision_id"])?;
    let snapshot_id = original_id(&snapshot["snapshot_id"])?;
    let mut seen = BTreeSet::new();
    let mut selected = 0;
    for row in rows_or_empty(&report["items"])?
    {
        let kind: Kind = serde_json::from_value(row["kind"].clone())?;
        let id = original_id(&row["id"])?;
        let copy = row["selected_for_copy"].as_bool().ok_or(Error::Integrity("인계 원문 선택 정보가 없습니다."))?;
        if !seen.insert((kind, id)) || original_id(&row["listed_in_revision"])? != revision
            || row.get("artifact").is_none() || !row["detail"].is_object()
        {
            return Err(Error::Integrity("인계 근거가 중복되거나 개정 또는 원문 정보가 다릅니다."));
        }
        if kind == Kind::Snapshot && (id != snapshot_id || row["artifact"] != snapshot["artifact"]
            || row["detail"]["content_hash"] != snapshot["content_hash"])
        {
            return Err(Error::Integrity("보고서의 스냅샷이 보존 설계와 다릅니다."));
        }
        let item = Evidence::row(kind, id, revision, row["name"].clone(), row["status"].clone(),
            row["artifact"].clone(), row["detail"].clone());
        if row["artifact_state"] != item.artifact_state || row["copy_state"] != cover(&item, copy, owner, members)?
        {
            return Err(Error::Integrity("보고서의 원문 복사 상태가 공유 범위와 다릅니다."));
        }
        if copy
        {
            selected += 1;
        }
    }
    let include = selected > 0;
    if !seen.contains(&(Kind::Snapshot, snapshot_id)) || selected > MAX_SELECTION
        || !report["rights_confirmed"].is_boolean()
        || (include && (report["inclusion"] != "include_selected_files" || report["rights_confirmed"] != true))
        || (!include && report["inclusion"] != "design_and_report")
    {
        return Err(Error::Integrity("인계 설계 또는 공유 권한과 선택 범위가 다릅니다."));
    }
    Ok(())
}

/// @brief 고정 설계와 보고서로 파일 목록을 재구성하고 이름, 순서, 길이와 원래 SHA-256을 대조한다.
fn handoff_scope(raw: &[u8]) -> Result<Value>
{
    if raw.len() as u64 > MAX_PACKAGE
    {
        return Err(Error::Resource("읽기 전용 인계 ZIP은 최대 8 MiB입니다."));
    }
    let count = crate::archive::central_entry_count(raw, 5..=MAX_FILES + 1)?;
    let mut zip = ZipArchive::new(Cursor::new(raw)).map_err(|_| Error::Integrity("인계 ZIP을 열 수 없습니다."))?;
    if zip.len() != count || zip.offset() != 0 || zip.has_overlapping_files().unwrap_or(true)
    {
        return Err(Error::Integrity("인계 ZIP의 파일 수 또는 위치가 다릅니다."));
    }
    let manifest = read_object(&mut zip, MANIFEST, 256 * 1024)?;
    let index = read_object(&mut zip, "project-index.json", MAX_PACKAGE)?;
    let report = read_object(&mut zip, "report.json", MAX_PACKAGE)?;
    let snapshot = &index["snapshot"];
    let owner = index["project_path"].as_str().ok_or(Error::Integrity("인계 프로젝트 경로가 없습니다."))?;
    crate::archive::validate_path(owner)?;
    if manifest["schema"] != HANDOFF_PROFILE || manifest["limitations"] != json!(LIMITATIONS)
        || index["schema"] != "rfad.handoff-index/0.1" || index["view_only"] != true || index["active_restore_supported"] != false
        || !owner.strip_prefix("projects/").is_some_and(|name| !name.is_empty() && !name.contains('/'))
        || manifest["project_path"] != owner || report["profile"] != EVIDENCE_PROFILE || report["limitations"] != manifest["limitations"]
    {
        return Err(Error::Integrity("인계 목록의 형식, 소유 경로 또는 읽기 전용 범위가 다릅니다."));
    }
    for field in ["project_id", "revision_id", "snapshot_id", "content_hash"]
    {
        if manifest[field] != snapshot[field] || manifest[field] != report[field]
        {
            return Err(Error::Integrity("인계 목록과 보고서의 원래 설계 정보가 다릅니다."));
        }
    }
    let mut members = Members::default();
    let design = members.include(&snapshot["artifact"], owner)?;
    let document = read_object(&mut zip, &design, 512 * 1024)?;
    if original_id(&document["project_id"])? != original_id(&snapshot["project_id"])?
        || document["revision_id"] != snapshot["revision_id"] || canonical_hash(&document)? != snapshot["content_hash"]
        || report["scope"] != summary(snapshot, &document, &[] as &[Value])["scope"]
    {
        return Err(Error::Integrity("인계 설계의 프로젝트, 개정, 해시 또는 보고 범위가 다릅니다."));
    }
    verify_items(&report, snapshot, owner, &mut members)?;
    members.inline("project-index.json", canonical_bytes(&index)?)?;
    members.inline("report.json", canonical_bytes(&report)?)?;
    members.inline("report.md", read_member(&mut zip, "report.md", MAX_PACKAGE)?)?;
    if zip.index_for_name(report::GRAPH_FILE).is_some()
    {
        members.inline(report::GRAPH_FILE, read_member(&mut zip, report::GRAPH_FILE, MAX_PACKAGE)?)?;
    }
    members.validate_names()?;
    if manifest["files"] != json!(members.files.values().collect::<Vec<_>>())
    {
        return Err(Error::Integrity("실제 인계 목록이 보고서의 원문 범위와 다릅니다."));
    }
    let plan = canonical_bytes(&manifest)?;
    let hash = sha256(&plan);
    let expected = std::iter::once((MANIFEST, plan.len() as u64, hash.as_str()))
        .chain(members.files.values().map(|file| (file.uri.as_str(), file.bytes, file.sha256.as_str())))
        .collect::<Vec<_>>();
    crate::archive::verify_stored_members(raw, expected.into_iter())?;
    Ok(json!({
        "profile": HANDOFF_PROFILE, "project_id": manifest["project_id"], "revision_id": manifest["revision_id"],
        "snapshot_id": manifest["snapshot_id"], "content_hash": manifest["content_hash"], "zip_entries": count,
        "items": report["items"], "scope": report["scope"]
    }))
}

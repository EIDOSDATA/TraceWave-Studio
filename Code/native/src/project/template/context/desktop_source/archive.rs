//! @brief 채택한 문헌의 보존 경로를 바꾸지 않고 사용자가 지정한 이중 ZIP에서 원문을 대조한다.

use super::{Error, SOURCE_LIMIT, Path, Project, Result, Uuid, Value, read_limited, rows, sha256};
use std::io::{Cursor, Read};

#[cfg(test)]
mod tests;

impl Project
{
    /// @brief 현재 선택한 도체의 채택 기록에 봉인된 자료 한 건의 실제 바이트를 반환한다.
    pub fn desktop_geometry_archive_member(&self, revision: Uuid, geometry: Uuid, path: &Path, role: &str)
        -> Result<Vec<u8>>
    {
        let source = self.desktop_geometry_source(revision, geometry)?;
        from_archive(&source["adoption"]["evidence"], path, role)
    }

    /// @brief 후보를 적용하기 전에도 내장 카드의 같은 근거와 대조한다.
    pub fn desktop_template_archive_member(&self, revision: Uuid, template_id: &str, path: &Path, role: &str)
        -> Result<Vec<u8>>
    {
        from_archive(self.template_source_evidence(revision, template_id)?, path, role)
    }
}

/// @brief 외부 ZIP 전체와 카드가 지목한 내부 ZIP, 선택 역할의 원문 순으로 해시를 확인한다.
fn from_archive(evidence: &Value, path: &Path, role: &str) -> Result<Vec<u8>>
{
    let mut matches = rows(&evidence["members"]).iter().filter(|item| item["role"] == role);
    let entry = matches.next().ok_or(Error::Unsupported("선택한 역할의 묶음 원문이 없습니다."))?;
    if matches.next().is_some()
    {
        return Err(Error::Integrity("카드에 같은 역할의 원문이 두 개 이상 있습니다."));
    }
    if !path.is_file() || !path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("zip"))
    {
        return Err(Error::Schema("봉인 출처와 대조할 ZIP 파일을 선택하십시오."));
    }
    let outer = read_limited(path, SOURCE_LIMIT)?;
    if evidence["archive_sha256"] != sha256(&outer)
    {
        return Err(Error::Integrity("선택한 묶음이 원래 카드의 SHA-256과 다릅니다."));
    }
    let inner = read_member(&outer, &evidence["inner_member"], &evidence["inner_sha256"])?;
    let raw = read_member(&inner, &entry["path"], &entry["sha256"])?;
    if role == "schematic_layout" && !raw.starts_with(b"%PDF-")
    {
        return Err(Error::Integrity("회로와 배치 원문이 PDF가 아닙니다."));
    }
    Ok(raw)
}

/// @brief 디스크에 풀지 않고 봉인 경로와 완전히 같은 항목만 상한 안에서 읽는다.
fn read_member(raw: &[u8], name: &Value, digest: &Value) -> Result<Vec<u8>>
{
    let path = name.as_str().ok_or(Error::Integrity("출처의 내부 경로가 없습니다."))?;
    let mut archive = zip::ZipArchive::new(Cursor::new(raw))
        .map_err(|_| Error::Integrity("문헌 ZIP의 항목 목록을 읽을 수 없습니다."))?;
    let file = archive.by_name(path).map_err(|_| Error::Integrity("원문 경로가 ZIP에 없습니다."))?;
    if !file.is_file() || file.name_raw() != path.as_bytes() || file.enclosed_name().is_none()
    {
        return Err(Error::Integrity("문헌 ZIP의 원래 파일 경로가 다릅니다."));
    }
    let expected = file.size();
    if expected > SOURCE_LIMIT
    {
        return Err(Error::Resource("문헌 묶음 안의 파일이 32 MiB를 초과합니다."));
    }
    let mut bytes = Vec::new();
    file.take(SOURCE_LIMIT + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != expected || *digest != sha256(&bytes)
    {
        return Err(Error::Integrity("문헌 묶음의 원문 크기 또는 해시가 다릅니다."));
    }
    Ok(bytes)
}

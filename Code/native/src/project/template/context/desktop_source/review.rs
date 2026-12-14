//! @brief 채택한 원문을 읽기 전용으로 대조하고 사용자가 요청한 사본만 새 파일로 복구한다.

use super::{Error, Path, PathBuf, Project, Result, Uuid, Value, archive, json, read_source_pdf, rows,
    sha256, verify_source_pdf};
use crate::project::result_pages::export_files::publish_single;

#[cfg(test)]
mod tests;

impl Project
{
    /// @brief 선택한 파일의 실제 길이와 해시, 검증을 통과한 Gerber의 행 또는 PDF 근거 쪽을 반환한다.
    pub fn review_desktop_geometry_source(
        &self, revision: Uuid, geometry: Uuid, file: &Path, role: &str,
    ) -> Result<Value>
    {
        let report = self.desktop_geometry_source(revision, geometry)?;
        let evidence = &report["adoption"]["evidence"];
        let (member, raw) = checked_file(evidence, file, role)?;
        let mut preview = json!({
            "role": role, "file_name": original_name(member)?, "sha256": sha256(&raw), "bytes": raw.len(),
            "pdf_pages": member["pdf_pages"], "record_hash": report["adoption"]["record_hash"],
        });
        if matches!(role, "top_copper" | "outline_reference")
        {
            preview["gerber"] = Value::String(checked_gerber(member, raw)?);
        }
        Ok(preview)
    }

    /// @brief 저장 선택기를 닫은 뒤 같은 도체와 개정의 ZIP을 다시 대조하고 원본과 같은 확장자로만 저장한다.
    pub fn save_desktop_geometry_member(
        &self, revision: Uuid, geometry: Uuid, file: &Path, role: &str, target: &Path,
    ) -> Result<()>
    {
        let report = self.desktop_geometry_source(revision, geometry)?;
        let evidence = &report["adoption"]["evidence"];
        let (entry, raw) = checked_member(evidence, file, role)?;
        publish_member(entry, target, self.protected_workspace(), &raw)
    }

    /// @brief 사용자가 시스템 뷰어를 직접 요청한 시점에도 복구한 PDF를 내부 문헌의 해시로 다시 검사한다.
    pub fn verify_desktop_geometry_member_pdf(
        &self, revision: Uuid, geometry: Uuid, file: &Path,
    ) -> Result<PathBuf>
    {
        let report = self.desktop_geometry_source(revision, geometry)?;
        let entry = archive::member(&report["adoption"]["evidence"], "schematic_layout")?;
        verify_source_pdf(entry, file)
    }
}

/// @brief 원문 대조가 끝난 뒤에만 저장 위치의 오류를 표시해 재시도와 원본 복구를 구분한다.
fn publish_member(entry: &Value, target: &Path, workspace: &Path, raw: &[u8]) -> Result<()>
{
    let suffix = Path::new(original_name(entry)?).extension()
        .ok_or(Error::Integrity("원문 확장자가 없습니다."))?;
    if !target.extension().is_some_and(|extension| extension.eq_ignore_ascii_case(suffix))
    {
        return Err(Error::Schema("원문과 같은 확장자를 사용하십시오.").at_field("target.extension"));
    }
    publish_single(target, workspace, raw).map_err(|error| error.at_field("target"))
}

/// @brief 저장 제안에는 문헌 경로의 마지막 일반 파일명만 사용한다.
fn original_name(member: &Value) -> Result<&str>
{
    let name = member["path"].as_str().ok_or(Error::Integrity("원문 경로가 없습니다."))?;
    crate::archive::validate_path(name)?;
    name.rsplit('/').next().ok_or(Error::Integrity("원래 파일명이 없습니다."))
}

/// @brief 도체의 봉인 정보가 지정한 원본만 읽고 직접 PDF와 묶음 안의 PDF를 혼용하지 않는다.
fn checked_file<'a>(evidence: &'a Value, file: &Path, role: &str) -> Result<(&'a Value, Vec<u8>)>
{
    match role
    {
        "pdf" => Ok((evidence, read_source_pdf(evidence, file)?.1)),
        _ => checked_member(evidence, file, role),
    }
}

/// @brief 묶음 사본에는 카드가 지정한 내부 파일만 허용하고 별도로 선택한 PDF는 제외한다.
fn checked_member<'a>(evidence: &'a Value, file: &Path, role: &str) -> Result<(&'a Value, Vec<u8>)>
{
    if !matches!(role, "top_copper" | "outline_reference" | "schematic_layout")
    {
        return Err(Error::Unsupported("현재 출처에서 대조할 수 없는 원문 종류입니다."));
    }
    let raw = archive::from_archive(evidence, file, role)?;
    Ok((archive::member(evidence, role)?, raw))
}

/// @brief 보존한 인용 행이 실제 파일의 해당 행과 같은지 확인하고 원래 줄바꿈을 유지한다.
fn checked_gerber(entry: &Value, raw: Vec<u8>) -> Result<String>
{
    let source = String::from_utf8(raw).map_err(|_| Error::Integrity("Gerber 원문을 읽을 수 없습니다."))?;
    let lines = source.lines().collect::<Vec<_>>();
    for span in rows(&entry["spans"])
    {
        let first = span["start"].as_u64().and_then(|n| usize::try_from(n).ok()).and_then(|n| n.checked_sub(1));
        let listed = rows(&span["lines"]);
        let exact = first.and_then(|start| lines.get(start..)).and_then(|rest| rest.get(..listed.len()));
        if listed.is_empty() || !exact.is_some_and(|actual| actual.iter().zip(listed)
            .all(|(line, value)| value.as_str() == Some(*line)))
        {
            return Err(Error::Integrity("카드의 Gerber 인용 행과 확인한 원문이 다릅니다."));
        }
    }
    Ok(source)
}

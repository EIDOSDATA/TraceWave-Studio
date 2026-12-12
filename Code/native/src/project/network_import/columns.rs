//! @brief 선택한 CSV 조건 파일의 명시 대응과 원문 재가져오기용 파서 기록을 구분한다.

use super::{SelectedNetworkFile, text};
use crate::{Error, Result};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Arc;

#[cfg(test)]
mod tests;

/// @brief 파일 또는 편집 화면에서 제공한 CSV 열 대응과 연결된 원래 파일이다.
#[derive(Clone)]
pub struct SelectedCsvColumns
{
    original: Option<Arc<SelectedNetworkFile>>,
    mapping: Value,
    source_sha256: Option<String>,
}

impl SelectedCsvColumns
{
    /// @brief CSV 복소 행렬에서 지원하는 포트 개수의 상한이다.
    pub const MAX_PORTS: usize = text::MAX_PORTS;

    /// @brief 명시 JSON 대응표 또는 공개 교환의 조건 파일에서 대응표를 읽는다.
    pub fn open(path: PathBuf) -> Result<Self>
    {
        let original = SelectedNetworkFile::open_with_limit(path, 1024 * 1024)?;
        let bytes = original.raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&original.raw);
        let mut document = crate::protocol::unique_json(bytes)?;
        let (mapping, source_sha256) = if document["schema"] != "rfad.network-export/0.1"
        {
            (document, None)
        }
        else if document.get("mapping").is_some_and(Value::is_null)
        {
            let (mapping, digest) = source_mapping(&document)?;
            (mapping, Some(digest))
        }
        else
        {
            (document["mapping"].take(), None)
        };
        if !mapping.is_object()
        {
            return Err(Error::Schema("선택한 JSON 파일에 CSV 열 대응이 없습니다."));
        }
        Ok(Self { original: Some(Arc::new(original)), mapping, source_sha256 })
    }

    /// @brief 화면에서 명시한 대응을 만들고 불러온 파일과 원문 검증을 이어간다.
    pub fn desktop_mapping(mapping: Value, seed: Option<&Self>) -> Self
    {
        Self
        {
            original: seed.and_then(|columns| columns.original.clone()),
            mapping,
            source_sha256: seed.and_then(|columns| columns.source_sha256.clone()),
        }
    }

    /// @brief 열 대응의 원래 파일 이름과 사용자가 제공한 값을 반환한다.
    pub fn description(&self) -> (&str, &Value)
    {
        (self.original.as_deref().map_or("화면에서 입력", SelectedNetworkFile::name), &self.mapping)
    }

    /// @brief 원문에서 복구한 대응에만 같은 바이트를 요구하고 직접 제공한 대응은 재사용한다.
    pub(super) fn mapping_for(&self, file: &SelectedNetworkFile) -> Result<&Value>
    {
        if self.source_sha256.as_ref().is_some_and(|digest| digest != &file.sha256)
        {
            return Err(Error::Conflict("CSV 원문과 조건 파일에 기록한 원문 SHA-256이 다릅니다."));
        }
        Ok(&self.mapping)
    }

    /// @brief 등록 직전에 사용자가 선택한 대응 파일 전체를 다시 대조한다.
    pub(super) fn check_original(&self) -> Result<()>
    {
        if let Some(original) = &self.original
        {
            original.check_original("CSV 열 대응이 검토 뒤 바뀌었거나 없어졌습니다. 대응표를 다시 선택하세요.")?;
        }
        Ok(())
    }
}

/// @brief 원문 내보내기의 최상위 대응이 null일 때만 명시적으로 보존한 CSV 파서 기록을 복구한다.
fn source_mapping(document: &Value) -> Result<(Value, String)>
{
    let provenance = &document["provenance"];
    let parser = &provenance["parser"];
    if parser["profile"] != "rfad.network-csv/0.1" || parser["format"] != "csv" || !parser["mapping"].is_object()
    {
        return Err(Error::Schema("선택한 조건 파일에 CSV 원문 열 대응이 없습니다."));
    }
    let digest = parser["source_sha256"].as_str().filter(|value| crate::archive::valid_digest(value))
        .ok_or(Error::Integrity("CSV 파서 기록에 원문 SHA-256이 없습니다."))?;
    if provenance["source_sha256"] != digest || document["dataset"]["raw"]["sha256"] != digest
    {
        return Err(Error::Integrity("CSV 원문 참조와 파서 기록의 SHA-256이 다릅니다."));
    }
    let mut mapping = parser["mapping"].clone();
    if mapping["delimiter"] == "\\t"
    {
        if parser["mapping_encoding"] != "tab_delimiter_as_backslash_t"
        {
            return Err(Error::Schema("CSV 원문의 탭 구분자 저장 방식이 확인되지 않았습니다."));
        }
        mapping["delimiter"] = Value::from("\t");
    }
    Ok((mapping, digest.to_owned()))
}

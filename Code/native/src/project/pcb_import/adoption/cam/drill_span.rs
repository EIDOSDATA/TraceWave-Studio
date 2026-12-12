//! @brief 명시한 부분 관통 범위를 기본 적층 전체의 기계 홀로 바꾸지 않도록 검토한다.

use crate::{Error, Result};
use serde_json::Value;

#[cfg(test)]
mod tests;

/// @brief 첫 객체를 후보에 추가하기 전에 드릴 파일별 관통 범위와 두께 방향의 도체층 수를 대조한다.
pub(super) fn check(document: &Value, records: &[Value]) -> Result<()>
{
    let conductors = document["stackup"].as_array().into_iter().flatten()
        .filter(|layer| layer["role"] == "conductor").count() as u64;
    let job_layers = records.iter().find(|record| record["data"]["schema"] == "rfad.gerber-job-read/0.1")
        .and_then(|record| record["data"]["job"]["GeneralSpecs"].get("LayerNumber"));
    for record in records
    {
        let data = &record["data"];
        if data["schema"] != "rfad.xnc-read/0.1" || data["holes"].as_array().is_none_or(Vec::is_empty)
        {
            continue;
        }
        let Some(tags) = data["file_attributes"][".FileFunction"].as_array() else
        {
            continue;
        };
        let fields = tags.iter().map(|tag| tag.as_str().unwrap_or_default().trim()).collect::<Vec<_>>();
        check_function(&fields, conductors, job_layers)?;
    }
    Ok(())
}

/// @brief Blind와 Buried는 별도 층별 가공이 필요하며 PTH와 NPTH의 도금 역할도 구별한다.
fn check_function(fields: &[&str], conductors: u64, job_layers: Option<&Value>) -> Result<()>
{
    if fields.iter().any(|field| field.eq_ignore_ascii_case("Blind") || field.eq_ignore_ascii_case("Buried"))
    {
        return Err(Error::Unsupported("부분 관통 XNC를 기본 적층 전체의 관통 홀로 적용할 수 없습니다."));
    }
    let expected = match fields.first().copied()
    {
        Some("Plated") => "PTH",
        Some("NonPlated") => "NPTH",
        _ => return Ok(()),
    };
    if fields.len() == 1
    {
        return Ok(());
    }
    let [_, first, last, rest @ ..] = fields else
    {
        return Err(Error::Schema("XNC의 시작층과 끝층을 함께 명시하십시오."));
    };
    if let Some(kind) = rest.first()
    {
        if !matches!(*kind, "PTH" | "NPTH")
        {
            return Err(Error::Unsupported("관통 범위를 확인할 수 없는 XNC 가공 종류입니다."));
        }
        if *kind != expected
        {
            return Err(Error::Conflict("XNC의 도금 분류와 관통 홀 종류가 다릅니다."));
        }
    }
    let start = layer_number(first)?;
    let end = layer_number(last)?;
    if start > end
    {
        return Err(Error::Schema("XNC의 시작층이 끝층보다 뒤에 있습니다."));
    }
    if start != 1 || end < conductors
    {
        return Err(Error::Unsupported("XNC의 명시한 가공 범위가 대상 기판의 일부 도체층만 지납니다."));
    }
    if end != conductors || job_layers.is_some_and(|count| count.as_u64() != Some(end))
    {
        return Err(Error::Conflict("XNC의 관통 범위가 제조 Job 또는 대상 기판의 도체층 수와 다릅니다."));
    }
    Ok(())
}

/// @brief XNC 파일의 층 번호는 1부터 시작하는 정수로 읽는다.
fn layer_number(field: &str) -> Result<u64>
{
    field.parse::<u64>().ok().filter(|number| *number > 0 && field.bytes().all(|byte| byte.is_ascii_digit()))
        .ok_or(Error::Schema("XNC 관통 범위에 양의 도체층 번호가 필요합니다."))
}

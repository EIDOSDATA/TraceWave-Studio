//! @brief 급전의 두 도체, 기준면과 수량을 저장하기 전에 검증한다.

use super::{NumericRule, missing_reference, require_fields, rows, scalar, stack::frequency_range, uuid};
use crate::{Error, Result};
use serde_json::Value;

pub(super) fn validate(document: &Value, record: &mut Value, path: &str) -> Result<()>
{
    require_fields(record, &["id", "name", "kind", "positive_geometry_id", "reference_geometry_id", "resistance",
        "reference_plane", "polarity", "direction", "validity_hz"], &["excitation_box"], path)?;
    if document["board"].is_null()
    {
        return Err(Error::Schema("적층, 패턴과 포트를 저장하려면 기판이 필요합니다.").at_field("board"));
    }
    if record["kind"] != "lumped"
    {
        return Err(Error::at_path("E_UNSUPPORTED", "현재 lumped 포트 의미 모델만 지원합니다.", &format!("{path}.kind")));
    }
    for field in ["positive_geometry_id", "reference_geometry_id"]
    {
        let id = uuid(&record[field], &format!("{path}.{field}"))?.to_string();
        if !rows(&document["geometry"]).iter().any(|shape| shape["id"] == id)
        {
            return Err(missing_reference("ports", record, field));
        }
    }
    if record["positive_geometry_id"] == record["reference_geometry_id"]
    {
        return Err(Error::at_path("E_PORT", "포트의 두 도체 참조는 달라야 합니다.", path));
    }
    scalar(document, &mut record["resistance"], "impedance", &format!("{path}.resistance"), NumericRule::Positive)?;
    let reference = record["reference_plane"].as_str().filter(|text| !text.trim().is_empty() && text.chars().count() <= 1024 && !text.contains('\0'))
        .ok_or_else(|| Error::at_path("E_SCHEMA", "설계 문자열이 유효하지 않습니다.", &format!("{path}.reference_plane")))?;
    if reference.len() > 4096
    {
        return Err(Error::at_path("E_RESOURCE", "설계 문자열의 UTF-8 길이가 상한을 초과합니다.", &format!("{path}.reference_plane")));
    }
    if !matches!(record["polarity"].as_i64(), Some(-1 | 1))
    {
        return Err(Error::at_path("E_PORT", "포트 극성은 +1 또는 -1이어야 합니다.", &format!("{path}.polarity")));
    }
    let direction = vector(&record["direction"], &format!("{path}.direction"))?;
    let norm = direction[0].hypot(direction[1]).hypot(direction[2]);
    if !norm.is_finite() || (norm-1.0).abs() > 1e-12 * norm.max(1.0)
    {
        return Err(Error::at_path("E_PORT", "포트 방향은 정규화된 단위 벡터여야 합니다.", &format!("{path}.direction")));
    }
    frequency_range(document, &mut record["validity_hz"], &format!("{path}.validity_hz"))?;
    if let Some(region) = record.get_mut("excitation_box")
    {
        let field = format!("{path}.excitation_box");
        require_fields(region, &["start", "stop"], &[], &field)?;
        let start = endpoint(document, &mut region["start"], &format!("{field}.start"))?;
        let stop = endpoint(document, &mut region["stop"], &format!("{field}.stop"))?;
        if start == stop && start.iter().all(Option::is_some)
        {
            return Err(Error::at_path("E_PORT", "급전 영역의 두 끝점은 같을 수 없습니다.", &field));
        }
    }
    Ok(())
}

pub(super) fn references(document: &Value, id: &str) -> Result<()>
{
    if let Some(target) = rows(&document["targets"]).iter().find(|target| target["port_id"] == id)
    {
        let path = format!("targets.{}.port_id", target["id"].as_str().unwrap_or_default());
        return Err(Error::at_path("E_CONFLICT", "목표가 참조한 포트가 없습니다.", &path));
    }
    Ok(())
}

fn vector(raw: &Value, path: &str) -> Result<[f64;3]>
{
    let Some([x,y,z]) = raw.as_array().map(Vec::as_slice) else
    {
        return Err(Error::at_path("E_PORT", "포트 방향은 유한 실수 3개여야 합니다.", path));
    };
    let number = |item: &Value| item.as_f64().filter(|value| value.is_finite())
        .ok_or_else(|| Error::at_path("E_PORT", "포트 방향은 유한 실수 3개여야 합니다.", path));
    Ok([number(x)?, number(y)?, number(z)?])
}

fn endpoint(document: &Value, raw: &mut Value, path: &str) -> Result<[Option<f64>;3]>
{
    let Some([x,y,z]) = raw.as_array_mut().map(Vec::as_mut_slice) else
    {
        return Err(Error::at_path("E_PORT", "급전 영역 끝점에는 길이 수량 세 개가 필요합니다.", path));
    };
    Ok([scalar(document, x, "length", &format!("{path}[0]"), NumericRule::Any)?,
        scalar(document, y, "length", &format!("{path}[1]"), NumericRule::Any)?,
        scalar(document, z, "length", &format!("{path}[2]"), NumericRule::Any)?])
}

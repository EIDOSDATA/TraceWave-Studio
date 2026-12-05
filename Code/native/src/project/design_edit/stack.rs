//! @brief 재료 물성과 적층을 저장하기 전 기존 참조와 실제 층 위치를 검증한다.

use super::{NumericRule, missing_reference, require_fields, rows, scalar, uuid};
use crate::{Error, Result};
use serde_json::Value;
use std::collections::BTreeSet;

pub(super) fn material(document: &Value, record: &mut Value, path: &str) -> Result<()>
{
    let fields = ["id", "name", "model", "epsilon_r", "tan_delta", "conductivity", "validity_hz", "source_refs", "assumptions"];
    require_fields(record, &fields, &[], path)?;
    if !matches!(record["model"].as_str(), Some("isotropic_constant" | "isotropic_constant_total_tan_delta"))
    {
        return Err(Error::at_path("E_UNSUPPORTED", "지원하지 않는 명시적 재료 모델입니다.", &format!("{path}.model")));
    }
    for (field, dimension, rule) in [("epsilon_r", "dimensionless", NumericRule::Positive),
        ("tan_delta", "dimensionless", NumericRule::Nonnegative), ("conductivity", "conductivity", NumericRule::Nonnegative)]
    {
        scalar(document, &mut record[field], dimension, &format!("{path}.{field}"), rule)?;
    }
    frequency_range(document, &mut record["validity_hz"], &format!("{path}.validity_hz"))?;
    for field in ["source_refs", "assumptions"]
    {
        let target = format!("{path}.{field}");
        let list = record[field].as_array().filter(|list| list.len() <= 128).ok_or_else(||
            Error::at_path("E_RESOURCE", "출처 또는 가정 목록은 최대 128개여야 합니다.", &target))?;
        for text in list
        {
            if text.as_str().is_none_or(|text| text.trim().is_empty() || text.chars().count() > 1024 || text.contains('\0'))
            {
                return Err(Error::at_path("E_SCHEMA", "설계 문자열이 유효하지 않습니다.", &target));
            }
            if text.as_str().is_some_and(|text| text.len() > 4096)
            {
                return Err(Error::at_path("E_RESOURCE", "설계 문자열의 UTF-8 길이가 상한을 초과합니다.", &target));
            }
        }
    }
    Ok(())
}

pub(super) fn frequency_range(document: &Value, range: &mut Value, path: &str) -> Result<()>
{
    require_fields(range, &["min", "max"], &[], path)?;
    let min = scalar(document, &mut range["min"], "frequency", &format!("{path}.min"), NumericRule::Positive)?;
    let max = scalar(document, &mut range["max"], "frequency", &format!("{path}.max"), NumericRule::Positive)?;
    if min.zip(max).is_some_and(|(first, last)| first >= last)
    {
        return Err(Error::at_path("E_SCHEMA", "주파수 유효 범위의 상한은 하한보다 커야 합니다.", path));
    }
    Ok(())
}

pub(super) fn layer(document: &Value, record: &mut Value, path: &str) -> Result<()>
{
    require_fields(record, &["id", "name", "role", "order", "z_min", "thickness", "material_id"], &[], path)?;
    if document["board"].is_null()
    {
        return Err(Error::Schema("적층, 패턴과 포트를 저장하려면 기판이 필요합니다.").at_field("board"));
    }
    if !matches!(record["role"].as_str(), Some("conductor" | "dielectric" | "coating" | "adhesive" | "air"))
    {
        return Err(Error::at_path("E_UNSUPPORTED", "지원하지 않는 층 역할입니다.", &format!("{path}.role")));
    }
    if record["order"].as_u64().is_none_or(|order| order >= 256)
    {
        return Err(Error::at_path("E_SCHEMA", "층 order는 중복되지 않는 범위 내 정수여야 합니다.", &format!("{path}.order")));
    }
    if !record["material_id"].is_null()
    {
        let id = uuid(&record["material_id"], &format!("{path}.material_id"))?;
        if !rows(&document["materials"]).iter().any(|row| row["id"] == id.to_string())
        {
            return Err(missing_reference("stackup", record, "material_id"));
        }
    }
    scalar(document, &mut record["z_min"], "length", &format!("{path}.z_min"), NumericRule::Any)?;
    scalar(document, &mut record["thickness"], "length", &format!("{path}.thickness"), NumericRule::Positive)?;
    Ok(())
}

/// @brief 참조 중인 재료를 지우고 다른 자료를 묵시적으로 대입하는 일을 막는다.
pub(super) fn material_references(document: &Value, id: &str) -> Result<()>
{
    for layer in rows(&document["stackup"])
    {
        if layer["material_id"] == id
        {
            return Err(missing_reference("stackup", layer, "material_id"));
        }
    }
    for geometry in rows(&document["geometry"])
    {
        if geometry["material_ref"] == id
        {
            return Err(missing_reference("geometry", geometry, "material_ref"));
        }
    }
    if rows(&document["pcb"]["holes"]).iter().any(|row| row["plating"]["material_ref"] == id)
    {
        return Err(Error::Schema("도금 홀이 참조하는 재료를 제거할 수 없습니다.").at_field("pcb.holes.plating.material_ref"));
    }
    let setup = &document["extensions"][crate::physical_setup::KEY];
    for section in ["surfaces", "parts"]
    {
        if let Some(row) = rows(&setup[section]).iter().find(|row| row["material_id"] == id)
        {
            return Err(missing_reference(section, row, "material_id"));
        }
    }
    Ok(())
}

pub(super) fn layer_references(document: &Value, id: &str) -> Result<()>
{
    for row in rows(&document["geometry"])
    {
        for key in ["layer_id", "end_layer_id"]
        {
            if row[key] == id
            {
                return Err(missing_reference("geometry", row, key));
            }
        }
    }
    if rows(&document["pcb"]["keepouts"]).iter().any(|row| rows(&row["layer_ids"]).iter().any(|value| value == id))
    {
        return Err(Error::Schema("금지 영역이 참조하는 층을 제거할 수 없습니다.").at_field("pcb.keepouts.layer_ids"));
    }
    Ok(())
}

/// @brief 적층 변경과 매개변수 변경은 같은 두께와 층 체적 기준을 사용한다.
pub(in crate::project) fn validate_intervals(document: &Value) -> Result<()>
{
    let mut orders = BTreeSet::new();
    let mut previous: Option<f64> = None;
    for row in rows(&document["stackup"])
    {
        let path = format!("stackup.{}", row["id"].as_str().unwrap_or_default());
        if row["order"].as_u64().filter(|order| *order < 256).is_none_or(|order| !orders.insert(order))
        {
            return Err(Error::at_path("E_SCHEMA", "층 order는 중복되지 않는 범위 내 정수여야 합니다.", &format!("{path}.order")));
        }
        let number = |raw: &Value| {
            raw["parameter_id"].as_str().map_or(raw, |id| &document["parameters"][id]["quantity"])["value_si"].as_f64()
        };
        let thickness = number(&row["thickness"]);
        if thickness.is_some_and(|thickness| thickness <= 0.0)
        {
            return Err(Error::at_path("E_SCHEMA", "수량이 허용된 양수 또는 비음수 범위를 벗어났습니다.", &format!("{path}.thickness")));
        }
        if let Some((lower, thickness)) = number(&row["z_min"]).zip(thickness)
        {
            let upper = lower + thickness;
            if !upper.is_finite() || upper <= lower
            {
                return Err(Error::at_path("E_SCHEMA", "층의 상부 위치를 float64로 표현할 수 없습니다.", &path));
            }
            if previous.is_some_and(|prior| lower < prior - 8.0 * ulp(prior).max(ulp(lower)))
            {
                return Err(Error::at_path("E_GEOMETRY", "적층 순서가 z 위치와 다르거나 층 부피가 겹칩니다.", &path));
            }
            previous = Some(upper);
        }
    }
    Ok(())
}

/// @brief 도체층의 변경으로 급전과 제조 금지 영역이 잘못된 층에 남지 않게 한다.
pub(super) fn validate_layers(document: &Value) -> Result<()>
{
    validate_intervals(document)?;
    let layers = rows(&document["stackup"]);
    let geometry = rows(&document["geometry"]);
    let layer = |id: &Value| layers.iter().find(|layer| layer["id"] == *id);
    for row in geometry
    {
        let Some(start) = layer(&row["layer_id"]) else
        {
            return Err(missing_reference("geometry", row, "layer_id"));
        };
        let path = format!("geometry.{}", row["id"].as_str().unwrap_or_default());
        if start["role"] != "conductor"
        {
            return Err(Error::at_path("E_GEOMETRY", "도체 패턴은 conductor 층에 속해야 합니다.", &format!("{path}.layer_id")));
        }
        if row["kind"] == "via"
        {
            let end = layer(&row["end_layer_id"]).ok_or_else(|| missing_reference("geometry", row, "end_layer_id"))?;
            let lower = start["order"].as_u64().unwrap_or_default();
            let upper = end["order"].as_u64().unwrap_or_default();
            if end["role"] != "conductor" || lower >= upper
            {
                return Err(Error::at_path("E_GEOMETRY", "비아는 아래쪽 도체층에서 위쪽 도체층으로 연결해야 합니다.", &format!("{path}.end_layer_id")));
            }
            for pin in rows(&row["pad_ids"])
            {
                let pad = geometry.iter().find(|item| item["id"] == *pin)
                    .ok_or_else(|| missing_reference("geometry", row, "pad_ids"))?;
                if pad["kind"] != "pad"
                {
                    return Err(Error::at_path("E_GEOMETRY", "비아 패드 참조는 pad 형상이어야 합니다.", &format!("{path}.pad_ids")));
                }
                let order = layer(&pad["layer_id"]).and_then(|layer| layer["order"].as_u64());
                if order.is_none_or(|order| !(lower..=upper).contains(&order))
                {
                    return Err(Error::at_path("E_GEOMETRY", "비아 패드가 연결 층 범위를 벗어났습니다.", &format!("{path}.pad_ids")));
                }
            }
        }
    }
    for area in rows(&document["pcb"]["keepouts"])
    {
        if rows(&area["layer_ids"]).iter().any(|id| layer(id).is_none_or(|layer| layer["role"] != "conductor"))
        {
            return Err(Error::at_path("E_SCHEMA", "금지 영역에는 현재 도체층이 필요합니다.",
                &format!("pcb.keepouts.{}.layer_ids", area["id"].as_str().unwrap_or_default())));
        }
    }
    Ok(())
}

pub(super) fn ulp(value: f64) -> f64
{
    let value = value.abs();
    if value == f64::MAX { value - value.next_down() } else { value.next_up() - value }
}

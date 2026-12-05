//! @brief 스칼라의 원래 SI 값·상태·출처를 유지하고 명시한 표시 단위만 환산한다.

use serde_json::{Value, json};

use super::{Candidate, Problem, has_fields};
use crate::project::result_conditions::display_number;

pub(in crate::project) const UNITS: &[(&str, &str, f64)] = &[
    ("m", "length", 1.0), ("mm", "length", 1e-3), ("um", "length", 1e-6),
    ("Hz", "frequency", 1.0), ("kHz", "frequency", 1e3), ("MHz", "frequency", 1e6), ("GHz", "frequency", 1e9),
    ("s", "time", 1.0), ("ms", "time", 1e-3), ("us", "time", 1e-6), ("ns", "time", 1e-9),
    ("rad", "angle", 1.0), ("deg", "angle", std::f64::consts::PI / 180.0),
    ("ohm", "impedance", 1.0), ("kohm", "impedance", 1e3),
    ("H", "inductance", 1.0), ("uH", "inductance", 1e-6), ("nH", "inductance", 1e-9),
    ("F", "capacitance", 1.0), ("uF", "capacitance", 1e-6), ("nF", "capacitance", 1e-9), ("pF", "capacitance", 1e-12),
    ("S/m", "conductivity", 1.0),
    ("W", "power", 1.0), ("mW", "power", 1e-3),
    ("1", "dimensionless", 1.0),
];
const QUANTITY_FIELDS: &[&str] = &["value_si", "dimension", "display_unit", "status", "source_refs"];

/// @brief 차원별 단위 목록을 등록된 표시 순서로 읽는다.
pub(in crate::project) fn unit_names(dimension: &str) -> Vec<&'static str>
{
    UNITS.iter().filter_map(|(label,kind,_)| (*kind == dimension).then_some(*label)).collect()
}

/// @brief 검토한 차원과 단위의 고정 SI 환산 배율을 제공한다.
pub(in crate::project) fn unit_scale(label: &str, dimension: &str) -> Option<f64>
{
    UNITS.iter().find_map(|(unit,kind,scale)| (*unit == label && *kind == dimension).then_some(*scale))
}

pub(super) fn input(value: &Value, dimension: Option<&str>) -> Candidate<Value>
{
    if has_fields(value, QUANTITY_FIELDS)
    {
        validate(value, dimension)?;
        return Ok(value.clone());
    }
    let text = value["text"].as_str().filter(|text| text.chars().count() <= 128);
    if !has_fields(value, &["text", "unit", "source_refs"]) || text.is_none()
    {
        return Err(Problem::new("E_SCHEMA", "값 문자열, 단위와 출처 수량이 필요합니다.", "quantity"));
    }
    let text = text.unwrap_or_default().trim();
    let (unit_dimension, scale) = unit(&value["unit"], dimension)?;
    let number = if text.is_empty()
    {
        None
    }
    else
    {
        let number = super::text::number(text, 0).map_err(|error| {
            Problem::new(error.code, error.message, "quantity.text")
        })?;
        Some(convert(number, number * scale)?)
    };
    let status = if number.is_some() { "user_entered" } else { "missing" };
    let quantity = json!({"value_si":number,"dimension":unit_dimension,"display_unit":value["unit"],
        "status":status,"source_refs":value["source_refs"]});
    validate(&quantity, dimension)?;
    Ok(quantity)
}

/// @brief 물리 차원과 출처가 명시된 배치 수량의 실제 SI 값을 돌려준다.
pub(in crate::project) fn finite_input_si(value: &Value, dimension: &str) -> crate::Result<f64>
{
    normalized_input(value,dimension)?["value_si"].as_f64().ok_or(crate::Error::Schema("배치 수량을 명시하십시오."))
}

/// @brief 공개 배치 입력을 원래 단위와 사용자 출처가 포함된 수량으로 읽는다.
pub(in crate::project) fn normalized_input(value: &Value, dimension: &str) -> crate::Result<Value>
{
    input(value,Some(dimension)).map_err(|problem| match problem.code {
        "E_UNIT" => crate::Error::Unit("배치 수량의 단위와 차원을 확인하십시오."),
        "E_NUMERIC" => crate::Error::Numeric("유한한 배치 수량이 필요합니다."),
        _ => crate::Error::Schema("값·단위·출처가 있는 배치 수량을 확인하십시오."),
    })
}

pub(super) fn display(value: &Value, dimension: Option<&str>) -> Candidate<String>
{
    let (number, scale) = validate(value, dimension)?;
    number.map_or(Ok(String::new()), |number| {
        convert(number, number / scale).map(display_number)
    })
}

fn validate(value: &Value, dimension: Option<&str>) -> Candidate<(Option<f64>, f64)>
{
    let (unit_dimension, scale) = unit(&value["display_unit"], dimension)?;
    let numeric = matches!(value["status"].as_str(), Some("user_entered" | "source_default" | "estimated"));
    let missing = matches!(value["status"].as_str(), Some("missing" | "not_applicable" | "unsupported"));
    if !has_fields(value, QUANTITY_FIELDS) || value["dimension"] != unit_dimension
        || value["source_refs"].as_array().is_none_or(|refs| {
            refs.iter().any(|item| item.as_str().is_none_or(|text| text.trim().is_empty()))
        })
        || !(numeric && value["value_si"].as_f64().is_some_and(f64::is_finite) || missing && value["value_si"].is_null())
    {
        return Err(Problem::new("E_UNIT", "수량 차원, 입력 상태, 유한 SI 값 또는 원본 출처가 유효하지 않습니다.", "quantity"));
    }
    Ok((value["value_si"].as_f64(), scale))
}

fn unit(value: &Value, expected: Option<&str>) -> Candidate<(&'static str, f64)>
{
    UNITS.iter().find(|(label, dimension, _)| value == *label && expected.is_none_or(|current| current == *dimension))
        .map(|(_, dimension, scale)| (*dimension, *scale))
        .ok_or(Problem::new("E_UNIT", "표시 단위와 수량의 물리 차원이 일치해야 합니다.", "quantity.display_unit"))
}

fn convert(original: f64, converted: f64) -> Candidate<f64>
{
    if !converted.is_finite() || (original != 0.0 && converted == 0.0)
    {
        return Err(Problem::new("E_UNIT", "수량 환산 값이 유한한 float64 범위를 벗어났습니다.", "quantity.value_si"));
    }
    Ok(converted + 0.0)
}

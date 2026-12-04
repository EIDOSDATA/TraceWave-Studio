//! @brief 측정 입력의 단위와 값 범위를 검토하고 원래 정규 값을 보존한다.

use super::measurement_form::SECTIONS;
use super::measurement_history::MEASUREMENT_PROFILE;
use super::network_import::parse_network_number;
use super::result_conditions::display_number;
use crate::{Error, Project, Result, canonical_bytes};
use serde_json::{Value, json};

const FREQUENCY_UNITS: &[&str] = &["Hz", "kHz", "MHz", "GHz"];

impl Project
{
    /// @brief 값이 바뀐 요청만 숫자로 해석하고 단위 표시를 별도로 반환한다.
    pub(crate) fn read_measurement_quantity(&self, input: &Value) -> Result<Value>
    {
        let path = input["path"].as_str().ok_or(Error::Schema("측정 필드 경로가 필요합니다."))?;
        let kind = quantity_kind(path)?;
        let unit = input["display_unit"].as_str().ok_or(Error::Unit("선택한 표시 단위를 지원하지 않습니다."))?;
        let preserved = input["input"].is_null();
        let value = if preserved
        {
            input["value"].clone()
        }
        else
        {
            parse_quantity(kind, &input["input"])?
        };
        let text = display_quantity(kind, &value, unit)?;
        let result = json!({"profile":MEASUREMENT_PROFILE,"path":path,"value":value,"text":text,"unit":unit,
            "units":quantity_units(kind),"original_preserved":preserved});
        canonical_bytes(&result)?;
        Ok(result)
    }
}

pub(super) fn quantity_kind(path: &str) -> Result<&'static str>
{
    if let Some((group, key)) = path.split_once('.')
    {
        if matches!(group, "calibration" | "uncertainty") && matches!(key, "frequency_range_hz.start" | "frequency_range_hz.stop")
        {
            return Ok("frequency_value");
        }
        if let Some(kind) = SECTIONS.iter().find(|(section, _)| *section == group).and_then(|(_, fields)|
            fields.iter().find(|(field, _, _)| *field == key).map(|(_, _, kind)| *kind))
        {
            return Ok(kind);
        }
        if group == "uncertainty"
        {
            return match key
            {
                "value" => Ok("uncertainty_value"),
                "coverage_factor" | "degrees_of_freedom" => Ok("scalar"),
                "coverage_probability" => Ok("probability"),
                "repetitions" => Ok("positive_integer"),
                "frequency_range_hz" => Ok("frequency_range"),
                _ => Err(Error::Schema("지원하지 않는 측정 필드 경로입니다.")),
            };
        }
    }
    Err(Error::Schema("지원하지 않는 측정 필드 경로입니다."))
}

pub(super) fn quantity_units(kind: &str) -> &'static [&'static str]
{
    match kind
    {
        "positive_number" | "frequency_value" | "frequency_range" => FREQUENCY_UNITS,
        "positive_integer" | "scalar" | "probability" => &["1"],
        "power" => &["dBm", "W", "mW"],
        "temperature" => &["degC", "K"],
        "humidity" => &["%", "1"],
        "uncertainty_value" => &["1","%","ohm","S","dB","deg"],
        _ => &[],
    }
}

pub(super) fn parse_quantity(kind: &str, input: &Value) -> Result<Value>
{
    if input.as_object().is_none_or(|fields| fields.len() != 2 || !fields.contains_key("text") || !fields.contains_key("unit"))
    {
        return Err(Error::Schema("측정 수량에 값 문자열과 단위가 필요합니다."));
    }
    let text = input["text"].as_str().filter(|text| text.chars().count() <= 128)
        .ok_or(Error::Unit("측정 수량의 문자열 또는 단위가 유효하지 않습니다."))?;
    let unit = input["unit"].as_str().filter(|unit| quantity_units(kind).contains(unit))
        .ok_or(Error::Unit("측정 수량의 문자열 또는 단위가 유효하지 않습니다."))?;
    if text.trim().is_empty()
    {
        return Ok(Value::Null);
    }
    let number = parse_network_number(text.trim())?;
    let value = match kind
    {
        "positive_number" | "frequency_value" => json!(conversion(number * frequency_scale(unit)?)? + 0.0),
        "positive_integer" =>
        {
            if number.fract() != 0.0 || !(1.0..=1_000_000.0).contains(&number)
            {
                return Err(Error::Schema("횟수는 1~1000000의 정수여야 합니다."));
            }
            json!(number as u64)
        }
        "scalar" | "probability" =>
        {
            if number <= 0.0 || (kind == "probability" && number >= 1.0)
            {
                return Err(Error::Schema("계수는 양수이고 포함 확률은 0과 1 사이여야 합니다."));
            }
            json!(number)
        }
        "power" if unit == "mW" => json!({"number":scaled(number, number / 1000.0)?,"unit":"W"}),
        "power" | "temperature" | "humidity" | "uncertainty_value" => json!({"number":number,"unit":unit}),
        _ => return Err(Error::Unit("숫자 입력을 지원하지 않는 측정 필드입니다.")),
    };
    verify_quantity(kind, &value)?;
    Ok(value)
}

/// @brief 선택 단위를 표시하되 보존 단위와 원래 수치에는 쓰지 않는다.
pub(super) fn display_quantity(kind: &str, value: &Value, unit: &str) -> Result<String>
{
    if !quantity_units(kind).contains(&unit)
    {
        return Err(Error::Unit("선택한 표시 단위를 지원하지 않습니다."));
    }
    if value.is_null()
    {
        return Ok(String::new());
    }
    let (number, source) = verify_quantity(kind, value)?;
    let output = match kind
    {
        "positive_number" | "frequency_value" => scaled(number, number / frequency_scale(unit)?)? + 0.0,
        _ if source == unit || source.is_empty() => number,
        "power" if source == "dBm" =>
        {
            let exponent = number / 10.0 - if unit == "W" {3.0} else {0.0};
            let converted = 10.0_f64.powf(exponent);
            if converted == 0.0
            {
                return Err(Error::Unit("전력 표시 환산 값이 표현 범위를 벗어났습니다."));
            }
            conversion(converted)?
        }
        "power" if unit == "dBm" => conversion(10.0 * number.log10() + 30.0)?,
        "power" => conversion(number * 1000.0)?,
        "temperature" => conversion(number + if unit == "K" {273.15} else {-273.15})?,
        "humidity" | "uncertainty_value" if matches!((source,unit), ("1","%") | ("%","1")) =>
            scaled(number, number * if unit == "%" {100.0} else {0.01})?,
        _ => return Err(Error::Unit("서로 다른 불확도 표현을 환산하지 않습니다.")),
    };
    Ok(display_number(output))
}

pub(super) fn verify_quantity<'a>(kind: &str, value: &'a Value) -> Result<(f64, &'a str)>
{
    let (number, unit) = match kind
    {
        "positive_number" | "frequency_value" | "positive_integer" | "scalar" | "probability" => (finite(value)?, ""),
        "power" | "temperature" | "humidity" | "uncertainty_value" =>
        {
            if value.as_object().is_none_or(|fields| fields.len() != 2 || !fields.contains_key("number") || !fields.contains_key("unit"))
            {
                return Err(Error::Schema("보존 수량에 숫자와 단위가 필요합니다."));
            }
            let number = finite(&value["number"])?;
            let unit = value["unit"].as_str().filter(|unit| if kind == "power" {matches!(*unit,"W" | "dBm")}
                else {quantity_units(kind).contains(unit)}).ok_or(Error::Unit("보존 수량의 단위가 해당 필드와 다릅니다."))?;
            (number, unit)
        }
        _ => return Err(Error::Unit("단일 수량으로 조회할 수 없는 필드입니다.")),
    };
    let valid = match kind
    {
        "positive_number" | "scalar" => number > 0.0,
        "frequency_value" | "uncertainty_value" => number >= 0.0,
        "positive_integer" => value.as_u64().is_some_and(|value| (1..=1_000_000).contains(&value)),
        "probability" => number > 0.0 && number < 1.0,
        "power" if unit == "W" => number >= 0.0,
        "temperature" => number >= if unit == "K" {0.0} else {-273.15},
        "humidity" => (0.0..=if unit == "%" {100.0} else {1.0}).contains(&number),
        _ => true,
    };
    if !valid
    {
        return Err(Error::Unit("측정 수량의 값이 정의역 밖입니다."));
    }
    Ok((number,unit))
}

fn finite(value: &Value) -> Result<f64>
{
    value.as_f64().filter(|value| value.is_finite()).ok_or(Error::Schema("유한 숫자가 필요합니다."))
}

fn frequency_scale(unit: &str) -> Result<f64>
{
    match unit
    {
        "Hz" => Ok(1.0),
        "kHz" => Ok(1e3),
        "MHz" => Ok(1e6),
        "GHz" => Ok(1e9),
        _ => Err(Error::Unit("주파수의 표시 단위를 확인할 수 없습니다.")),
    }
}

fn scaled(original: f64, converted: f64) -> Result<f64>
{
    if original != 0.0 && converted == 0.0
    {
        return Err(Error::Unit("단위 변환 결과가 float64의 최소 크기보다 작습니다."));
    }
    conversion(converted)
}

fn conversion(number: f64) -> Result<f64>
{
    if !number.is_finite()
    {
        return Err(Error::Unit("수량 환산 값이 유한한 범위를 벗어났습니다."));
    }
    Ok(number)
}

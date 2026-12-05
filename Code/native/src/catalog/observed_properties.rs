//! @brief 재료의 게시물성에 붙은 조건과 자동 채택이 제한되는 근거를 계산한다.

use serde_json::{Value, json};
use std::collections::BTreeSet;

/// @brief 지정한 물성에서 사용자 검토나 근사값이 필요한 사유를 안정된 순서로 반환한다.
pub(crate) fn adoption_reasons(record: &Value, property: &str) -> BTreeSet<&'static str>
{
    let kind = record["value_type"].as_str().unwrap_or_default().to_ascii_lowercase();
    let descriptors = ["value_type", "material_family", "model", "axis", "anisotropy"].iter()
        .map(|key| record[*key].as_str().map(str::to_owned).unwrap_or_else(|| record[*key].to_string()))
        .collect::<Vec<_>>().join(" ").to_ascii_lowercase();
    let mut reasons = BTreeSet::new();
    if truthy(&record["data_conflict"]) || record["review_flags"].to_string().contains("published_source_conflict")
    {
        reasons.insert("published_source_conflict");
    }
    if !record["relative_permeability"].is_null() && record["relative_permeability"].as_f64() != Some(1.0)
        && record["relative_permeability"] != true
    {
        reasons.insert("nonunit_relative_permeability");
    }
    if truthy(&record["anisotropic"]) || ["anisotrop", "orthotrop", "tensor"].iter().any(|value| descriptors.contains(value))
        || ["epsilon_tensor", "epsilon_r_tensor", "permittivity_tensor"].iter().any(|key| !record[*key].is_null())
    {
        reasons.insert("anisotropic_or_tensor_material");
    }
    if property == "dk" && kind.contains("effective")
    {
        reasons.insert("effective_permittivity");
    }
    if property == "dk" && kind.contains("process_and_design")
    {
        reasons.insert("ambiguous_process_and_design");
    }
    if ["_min", "_max"].iter().any(|suffix| !record[format!("{property}{suffix}")].is_null())
    {
        reasons.insert("range_requires_explicit_value");
    }
    if truthy(&record[format!("{property}_comparison")]) || (property == "df" && truthy(&record["df_limit_operator"]))
    {
        reasons.insert("qualified_value_requires_explicit_value");
    }
    if kind.contains("range") || (property == "df" && (kind.contains("maximum") || kind.contains("limit")))
    {
        reasons.insert("published_range_or_limit");
    }
    reasons
}

/// @brief 공통 관측 조건과 Dk 또는 Df의 개별 시험 조건을 반환한다.
pub(crate) fn property_conditions(record: &Value, property: &str) -> Value
{
    let mut result = json!({});
    for field in ["manufacturer", "product", "laminate_manufacturer", "material_form", "construction", "glass_style",
        "resin_content_pct", "thickness_mm", "axis", "conditioning", "temperature_c", "conditioning_temperature_c", "relative_humidity_pct"]
    {
        result[field] = record[field].clone();
    }
    let (frequency, method) = if property == "df" {("df_frequency_ghz", "df_method")} else {("frequency_ghz", "method")};
    result["frequency_ghz"] = record[frequency].clone();
    result["method"] = record[method].clone();
    result
}

fn truthy(value: &Value) -> bool
{
    match value
    {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_f64() != Some(0.0),
        Value::String(value) => !value.is_empty(),
        Value::Array(value) => !value.is_empty(),
        Value::Object(value) => !value.is_empty(),
    }
}

pub(crate) fn missing_condition(value: &Value) -> bool
{
    value.is_null() || value.as_str().is_some_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(),
        "" | "not stated" | "not specified" | "unknown" | "unspecified" | "n/a"))
}

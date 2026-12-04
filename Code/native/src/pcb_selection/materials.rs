//! @brief Dk·Df·전도도를 각각 원본 관측 또는 사용자 입력으로 고정한다.

use super::{Error, Result, Value, json, list};
use super::preview::{decision, number, quantity, strict, text, uuid};
use crate::catalog::SelectionReader;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub(super) const LEGACY_MODEL: &str = "isotropic_constant";
pub(super) const TOTAL_TAN_DELTA_MODEL: &str = "isotropic_constant_total_tan_delta";

pub(super) struct MaterialSelection
{
    pub materials: Vec<Value>,
    pub keys: BTreeMap<String, Uuid>,
    pub decisions: Vec<Value>,
    pub issues: Vec<Value>,
}

pub(super) fn build_materials(document: &Value, specification: &Value, selection_id: Uuid,
    mut reader: Option<&mut SelectionReader>) -> Result<MaterialSelection>
{
    let mut materials: BTreeMap<String, Value> = list(&document["materials"])?.iter().map(|material| {
        Ok((text(&material["id"], 36)?.to_owned(), material.clone()))
    }).collect::<Result<_>>()?;
    let mappings = specification["material_ids"].as_object();
    let items = list(&specification["materials"])?;
    if items.len() > 16
    {
        return Err(Error::Resource("한 번에 최대 16개 재료를 선택할 수 있습니다."));
    }
    let mut selected = MaterialSelection {materials:Vec::new(),keys:BTreeMap::new(),decisions:Vec::new(),issues:Vec::new()};
    let mut used = BTreeSet::new();
    for item in items
    {
        strict(item, &["key", "name", "properties", "validity_hz"], &["model", "model_reason"])?;
        let key = text(&item["key"], 128)?;
        let matching = mappings.and_then(|members| members.get(key));
        let id = matching.map_or_else(|| Ok(Uuid::new_v5(&selection_id, format!("material:{key}").as_bytes())), uuid)?;
        let id_text = id.to_string();
        let previous = materials.get(&id_text);
        if matching.is_some() && previous.is_none()
        {
            return Err(Error::Schema("대응할 기존 재료 ID가 없습니다."));
        }
        if matching.is_none() && previous.is_some()
        {
            return Err(Error::Conflict("새 선택의 재료 ID가 기존 재료와 충돌합니다."));
        }
        if !used.insert(id) || selected.keys.insert(key.to_owned(), id).is_some()
        {
            return Err(Error::Schema("재료 ID 또는 선택 키가 중복됩니다."));
        }
        if previous.is_some_and(|material| material["model"] != LEGACY_MODEL) && item.get("model").is_none()
        {
            return Err(Error::Schema("기존 손실 모델을 바꿀 때 모델과 근거를 명시해야 합니다."));
        }
        let updated = build_material(id, item, reader.as_deref_mut(), &mut selected)?;
        materials.insert(id_text, updated);
    }
    if mappings.is_some_and(|entries| entries.keys().any(|key| !selected.keys.contains_key(key)))
    {
        return Err(Error::Schema("선택하지 않은 재료의 대응 키가 있습니다."));
    }
    selected.materials = materials.into_values().collect();
    Ok(selected)
}

fn build_material(id: Uuid, item: &Value, mut reader: Option<&mut SelectionReader>, selected: &mut MaterialSelection) -> Result<Value>
{
    const PROPERTIES: [(&str, Option<&str>, &str, &str); 3] = [
        ("epsilon_r", Some("dk"), "dimensionless", "1"), ("tan_delta", Some("df"), "dimensionless", "1"),
        ("conductivity", None, "conductivity", "S/m"),
    ];
    let model = item.get("model").map_or(Ok(LEGACY_MODEL), |value| text(value, 128))?;
    if !matches!(model, LEGACY_MODEL | TOTAL_TAN_DELTA_MODEL)
    {
        return Err(Error::Unsupported("지원하지 않는 재료 손실 모델입니다."));
    }
    if item.get("model").is_some() != item.get("model_reason").is_some()
    {
        return Err(Error::Schema("손실 모델과 선택 이유를 함께 지정해야 합니다."));
    }
    let mut assumptions = Vec::new();
    let mut refs = Vec::new();
    if let Some(reason) = item.get("model_reason")
    {
        let reason = text(reason, 512)?;
        selected.decisions.push(decision("materials", id, "model", &json!(model), "user_assumption", reason, [None, None])?);
        assumptions.push(format!("model: {reason}"));
    }
    let mut result = json!({"id":id,"name":text(&item["name"],256)?,"model":model,"validity_hz":{}});
    strict(&item["properties"], &["epsilon_r", "tan_delta", "conductivity"], &[])?;
    let mut conditions = Vec::new();
    for (field, property, dimension, unit) in PROPERTIES
    {
        let choice = &item["properties"][field];
        strict(choice, &["mode", "reason"], &["value", "record_id"])?;
        let reason = text(&choice["reason"], 512)?;
        let mode = choice["mode"].as_str().ok_or(Error::Schema("물성 선택 방식을 지정하십시오."))?;
        if (mode == "user") != choice.get("value").is_some()
        {
            return Err(Error::Schema("사용자가 명시한 선택에는 값이 필요합니다."));
        }
        let source = choice.get("record_id").map(|value| {
            let reader = reader.as_deref_mut().ok_or(Error::Resource("출처가 있는 선택에는 카탈로그 개정이 필요합니다."))?;
            reader.observation(text(value, 256)?)
        }).transpose()?;
        let evidence = source.as_ref().map(|(_, id)| id.as_str());
        let observed = source.as_ref().and_then(|(record, _)| property.map(|property| (record, property)));
        let blocked = observed.is_some_and(|(record, property)| adoption_blocked(record, property));
        let (value, basis, status) = match mode
        {
            "missing" => (None,"missing","missing"),
            "catalog" =>
            {
                let (record, property) = observed.ok_or(Error::Schema("Dk와 Df의 명시적인 관측만 채택할 수 있습니다."))?;
                if blocked
                {
                    return Err(Error::Unsupported("이 관측을 상수 물성으로 적용하려면 명시적인 사용자 근사와 이유가 필요합니다."));
                }
                (Some(property_number(&record[property], field == "epsilon_r")?),"published","source_default")
            }
            "user" =>
            {
                if blocked
                {
                    selected.issues.push(issue("W_EXPLICIT_MATERIAL_APPROXIMATION", field,
                        "미지원 또는 한정된 원문을 사용자가 명시적으로 근사했습니다. 물리 검증 승인이 아닙니다."));
                }
                (Some(property_number(&choice["value"], field == "epsilon_r")?),
                    if evidence.is_some() {"user_override"} else {"user_assumption"},"user_entered")
            }
            _ => return Err(Error::Schema("지원하지 않는 물성 선택 방식입니다.")),
        };
        if let Some((record, property)) = observed
        {
            let source_conditions = property_conditions(record, property);
            if ["frequency_ghz", "method", "axis"].iter().any(|key| missing(&source_conditions[*key]))
            {
                selected.issues.push(issue("W_SOURCE_CONDITIONS_INCOMPLETE", field,
                    "원문 주파수, 시험법 또는 방향에 미정 조건이 있습니다. 다른 물성의 조건으로 채우지 않았습니다."));
            }
            conditions.push(source_conditions);
        }
        let pointer = observed.and_then(|(record, property)| record.get(property).map(|_| if property == "dk" {"/dk"} else {"/df"}));
        let quantity = quantity(value, dimension, unit, status, evidence);
        selected.decisions.push(decision("materials", id, field, &quantity, basis, reason, [evidence, pointer])?);
        result[field] = quantity;
        assumptions.push(format!("{field}: {reason}"));
        if let Some(evidence) = evidence && !refs.iter().any(|value| value == evidence)
        {
            refs.push(evidence.to_owned());
        }
    }
    let validity = &item["validity_hz"];
    strict(validity, &["min", "max", "reason"], &[])?;
    let validity_reason = text(&validity["reason"], 512)?;
    for boundary in ["min", "max"]
    {
        let value = number(&validity[boundary], true, true)?;
        let basis = if value.is_some() {"user_assumption"} else {"missing"};
        let quantity = quantity(value, "frequency", "Hz", "user_entered", None);
        selected.decisions.push(decision("materials", id, &format!("validity_hz.{boundary}"), &quantity, basis, validity_reason, [None, None])?);
        result["validity_hz"][boundary] = quantity;
    }
    if let (Some(lower), Some(upper)) = (result["validity_hz"]["min"]["value_si"].as_f64(), result["validity_hz"]["max"]["value_si"].as_f64())
        && lower > upper
    {
        return Err(Error::Schema("물성의 적용 대역 하한이 상한보다 큽니다."));
    }
    assumptions.push(format!("validity_hz: {validity_reason}"));
    if conditions.len() == 2 && conditions[0] != conditions[1]
    {
        selected.issues.push(issue("W_INDEPENDENT_PROPERTY_CONDITIONS", "properties",
            "Dk와 Df의 원문 조건이 다릅니다. 각 선택을 독립적으로 보존했으며 같은 측정 쌍으로 확정하지 않았습니다."));
    }
    if !refs.is_empty()
    {
        selected.issues.push(issue("W_USER_DEFINED_MODEL_BAND", "validity_hz",
            "적용 대역은 사용자의 상수 모델 가정이며 원문의 보증 대역을 확장한 것이 아닙니다."));
    }
    result["source_refs"] = json!(refs);
    result["assumptions"] = json!(assumptions);
    Ok(result)
}

fn property_number(value: &Value, positive: bool) -> Result<f64>
{
    number(value, positive, false)?.filter(|value| *value >= 0.0).ok_or(Error::Schema("재료 물성에는 유효한 수치가 필요합니다."))
}

fn adoption_blocked(record: &Value, property: &str) -> bool
{
    let kind = record["value_type"].as_str().unwrap_or_default().to_ascii_lowercase();
    let descriptors = ["value_type", "material_family", "model", "axis", "anisotropy"].iter()
        .filter_map(|key| record[*key].as_str()).collect::<Vec<_>>().join(" ").to_ascii_lowercase();
    truthy(&record["data_conflict"]) || record["review_flags"].to_string().contains("published_source_conflict")
        || (!record["relative_permeability"].is_null() && record["relative_permeability"].as_f64() != Some(1.0))
        || truthy(&record["anisotropic"]) || ["anisotrop", "orthotrop", "tensor"].iter().any(|value| descriptors.contains(value))
        || ["epsilon_tensor", "epsilon_r_tensor", "permittivity_tensor"].iter().any(|key| !record[*key].is_null())
        || (property == "dk" && (kind.contains("effective") || kind.contains("process_and_design")))
        || ["_min", "_max"].iter().any(|suffix| !record[format!("{property}{suffix}")].is_null())
        || truthy(&record[format!("{property}_comparison")]) || (property == "df" && truthy(&record["df_limit_operator"]))
        || kind.contains("range") || (property == "df" && (kind.contains("maximum") || kind.contains("limit")))
}

fn property_conditions(record: &Value, property: &str) -> Value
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

fn missing(value: &Value) -> bool
{
    value.is_null() || value.as_str().is_some_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(),
        "" | "not stated" | "not specified" | "unknown" | "unspecified" | "n/a"))
}

fn issue(code: &str, field: &str, message: &str) -> Value
{
    json!({"code":code,"severity":"warning","field":field,"message":message})
}

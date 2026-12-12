//! @brief 카드의 명시 입력, 근거 선택과 제한된 초기 길이 산술을 보존한다.

use super::{ARC, Draft, IFA, Issue, MONOPOLE, fields, rows};
use crate::project::{network_import::quantity::unit_scale, result_conditions::display_significant_number};
use serde_json::{Map, Value, json};
use std::f64::consts::TAU;

#[cfg(test)]
mod tests;

const C0: f64 = 299792458.0;
const QUANTITY_FIELDS: &[&str] = &["value_si", "dimension", "display_unit", "status", "source_refs"];

pub(super) fn quantity(value: f64, dimension: &str, unit: &str, status: &str, sources: Value) -> Value
{
    json!({"value_si":value,"dimension":dimension,"display_unit":unit,"status":status,"source_refs":sources})
}

/// @brief 파생 후보에 필요한 수량에서 누락 또는 매개변수 참조를 추정하지 않는다.
pub(super) fn literal(value: &Value, dimension: &str, field: &str) -> Draft<f64>
{
    if value.get("parameter_id").is_some()
    {
        return Err(Issue::at("E_UNSUPPORTED","템플릿 초기 입력은 literal Quantity만 지원합니다.",field));
    }
    fields(value,QUANTITY_FIELDS,field)?;
    let source_field = format!("{field}.source_refs");
    let sources = value["source_refs"].as_array().filter(|sources| sources.len() <= 128)
        .ok_or_else(|| Issue::at("E_RESOURCE","출처 또는 가정 목록은 최대 128개여야 합니다.",&source_field))?;
    for source in sources
    {
        text(source,&source_field)?;
    }
    let unit = value["display_unit"].as_str().unwrap_or_default();
    let own_dimension = value["dimension"].as_str().unwrap_or_default();
    if unit_scale(unit,own_dimension).is_none()
    {
        return Err(Issue::at("E_UNIT","표시 단위와 물리 차원이 일치하지 않습니다.",field));
    }
    if own_dimension != dimension
    {
        return Err(Issue::at("E_UNIT","필드의 물리 차원과 수량이 일치하지 않습니다.",field));
    }
    match value["status"].as_str()
    {
        Some("user_entered" | "source_default" | "estimated") =>
        {
            if value["value_si"].as_number().is_some_and(|number| !number.is_f64())
            {
                return Err(Issue::at("E_SCHEMA","저장된 SI 값은 float64여야 합니다.",field));
            }
            value["value_si"].as_f64().filter(|value| value.is_finite())
                .ok_or_else(|| Issue::at("E_UNIT","값은 불리언을 제외한 정수 또는 실수여야 합니다.",field))
        }
        Some("missing" | "not_applicable" | "unsupported") if value["value_si"].is_null() =>
            Err(Issue::at("E_GEOMETRY","후보 생성에 필요한 치수가 미정입니다.",field)),
        Some("missing" | "not_applicable" | "unsupported") =>
            Err(Issue::at("E_UNIT","값이 없는 상태에는 None만 사용할 수 있습니다.",field)),
        Some("conflicting") =>
            Err(Issue::at("E_UNIT","conflicting은 후보 및 선택 근거 모델 구현 전 지원하지 않습니다.",field)),
        _ => Err(Issue::at("E_UNIT","지원하지 않는 차원 또는 입력 상태입니다.",field)),
    }
}

pub(super) fn text<'a>(input: &'a Value, field: &str) -> Draft<&'a str>
{
    let value = input.as_str().filter(|value| !value.trim().is_empty() && value.chars().count() <= 1024 && !value.contains('\0'))
        .ok_or_else(|| Issue::at("E_SCHEMA","설계 문자열이 유효하지 않습니다.",field))?;
    Ok(value)
}

fn normalize_quantity(value: &Value, dimension: &str, field: &str) -> Draft<Value>
{
    let normalized = if value.as_object().is_some_and(|fields| fields.len() == 2
        && fields.contains_key("value") && fields.contains_key("unit"))
    {
        let entered = value["value"].as_str().filter(|text| !text.trim().is_empty() && text.chars().count() <= 128)
            .ok_or_else(|| Issue::at("E_UNIT","숫자 표시 입력은 비어 있지 않은 문자열이어야 합니다.",field))?;
        let bad = || Issue::at("E_UNIT","표시 입력의 숫자 또는 단위가 올바르지 않습니다.",field);
        let number = parse_number(entered.trim()).ok_or_else(bad)?;
        let unit = value["unit"].as_str().ok_or_else(bad)?;
        let actual_dimension = [dimension,"length","angle","frequency","impedance","dimensionless","conductivity",
            "time","inductance","capacitance","power"].into_iter().find(|dimension| unit_scale(unit,dimension).is_some())
            .ok_or_else(bad)?;
        let value = number * unit_scale(unit,actual_dimension).expect("지원하는 표시 단위입니다.");
        if !value.is_finite() || (number != 0.0 && value == 0.0)
        {
            return Err(bad());
        }
        quantity(value + 0.0,actual_dimension,unit,"user_entered",json!([]))
    }
    else
    {
        value.clone()
    };
    literal(&normalized,dimension,field)?;
    Ok(normalized)
}

fn parse_number(entered: &str) -> Option<f64>
{
    let bytes = entered.as_bytes();
    if bytes.iter().enumerate().any(|(index,byte)| *byte == b'_'
        && (index == 0 || !bytes[index-1].is_ascii_digit() || !bytes.get(index+1).is_some_and(u8::is_ascii_digit)))
    {
        return None;
    }
    crate::project::network_import::parse_network_number(&entered.replace('_', "")).ok()
}

fn normalize_inputs(card: &Value, requested: &Value, calculated: Option<(&str, &str, &Value)>) -> Draft<Value>
{
    let descriptors = rows(&card["input_fields"]);
    let keys: Vec<_> = descriptors.iter().filter_map(|row| row["key"].as_str()).collect();
    fields(requested,&keys,"explicit_inputs")?;
    let mut result = Map::new();
    for (descriptor,key) in descriptors.iter().zip(keys)
    {
        let value = &requested[key];
        let reference = &card["reference_inputs"][key]["quantity"];
        let field = format!("explicit_inputs.{key}");
        let normalized = if let Some((calculated_key,source,quantity)) = calculated
            && key == calculated_key && *value == json!({"source":source})
        {
            quantity.clone()
        }
        else if *value == json!({"source":"card"}) && !reference.is_null()
        {
            reference.clone()
        }
        else
        {
            let dimension = descriptor["dimension"].as_str().unwrap_or_default();
            let mut normalized = normalize_quantity(value,dimension,&field)?;
            if !reference.is_null()
            {
                let mut refs = Vec::new();
                for source in rows(&normalized["source_refs"]).iter().chain(rows(&reference["source_refs"]))
                {
                    if !refs.contains(source)
                    {
                        refs.push(source.clone());
                    }
                }
                normalized["source_refs"] = json!(refs);
                if normalized["value_si"] != reference["value_si"] && normalized["status"] == "source_default"
                {
                    normalized["status"] = json!("user_entered");
                }
            }
            normalized
        };
        result.insert(key.to_owned(),normalized);
    }
    Ok(Value::Object(result))
}

/// @brief 명시 계산에 사용할 한 목표 개정의 자유공간 경로 길이를 보존한다.
fn target_length(card: &Value, requested: &Value, targets: &[Value]) -> Draft<Option<(&'static str, Value)>>
{
    let (key,arc) = match card["template_id"].as_str()
    {
        Some(ARC) => ("radius",true),
        Some(IFA) => ("radiator_length",false),
        _ => return Ok(None),
    };
    if requested[key] != json!({"source":"target_quarter_wave"})
    {
        return Ok(None);
    }
    let [target] = targets else
    {
        return Err(Issue::at("E_SCHEMA","치수를 계산할 설계 목표 한 개를 선택하십시오.","target_refs"));
    };
    let (frequency, _, path) = goal_quarter_wave(target)
        .ok_or_else(|| Issue::at("E_UNIT","목표 대역의 양수 주파수가 필요합니다.","target_refs"))?;
    let value = |name: &str, dimension: &str| {
        let field = format!("explicit_inputs.{name}");
        let quantity = normalize_quantity(&requested[name],dimension,&field)?;
        literal(&quantity,dimension,&field)
    };
    let (length,basis) = if arc
    {
        let sweep = value("sweep_angle","angle")?.abs();
        if sweep <= 0.0 || sweep >= TAU
        {
            return Err(Issue::at("E_GEOMETRY","0도와 360도 사이의 원호 전개각이 필요합니다.","explicit_inputs.sweep_angle"));
        }
        (path/sweep,"급전 접속점부터 원호 개방단까지의 중심선 길이")
    }
    else
    {
        let top = value("ground_bottom","length")?+value("ground_height","length")?;
        let vertical = value("radiator_y","length")?-top;
        if vertical <= 0.0
        {
            return Err(Issue::at("E_GEOMETRY","방사 가지는 접지 상단보다 높아야 합니다.","explicit_inputs.radiator_y"));
        }
        (path-vertical+value("short_x","length")?-value("radiator_start_x","length")?,
            "접지 상단부터 단락 가지를 거쳐 방사 가지의 우측 개방단까지의 중심선 길이")
    };
    if !length.is_finite() || length <= 0.0
    {
        return Err(Issue::at("E_GEOMETRY","고정한 경로로는 목표의 양수 방사 치수를 만들 수 없습니다.",&format!("explicit_inputs.{key}")));
    }
    let target_id = super::key(target);
    let revision = target["revision_id"].as_str().unwrap_or_default();
    let frequency_text = display_significant_number(frequency,17);
    Ok(Some((key,quantity(length,"length","mm","estimated",json!([
        format!("설계 목표 {target_id} / 개정 {revision}"),
        format!("자유공간 1/4 파장 / {frequency_text} Hz / {basis}"),
    ])))))
}

/// @brief 카드의 초기식은 명시 조건으로 길이 하나를 계산하고 RF 검증은 수행하지 않는다.
pub(super) fn normalize(card: &Value, requested: &Value, mode: &str, seed: &Value, targets: &[Value]) -> Draft<(Value,Value)>
{
    if card.get("modes").map_or(mode != "explicit_geometry",|modes| !rows(modes).iter().any(|item| item == mode))
    {
        return Err(Issue::at("E_UNSUPPORTED","이 카드는 요청한 초기 후보 방식을 지원하지 않습니다.","mode"));
    }
    if mode == "explicit_geometry"
    {
        if !seed.is_null()
        {
            return Err(Issue::at("E_SCHEMA","명시 기하 요청에는 초기식 입력을 함께 보낼 수 없습니다.","seed"));
        }
        let estimate = target_length(card,requested,targets)?;
        return Ok((normalize_inputs(card,requested,estimate.as_ref().map(|(key,value)| (*key,"target_quarter_wave",value)))?,Value::Null));
    }
    if card["template_id"] != MONOPOLE
    {
        return Err(Issue::at("E_UNSUPPORTED","이 topology의 초기 RF 합성은 지원하지 않습니다.","mode"));
    }
    fields(seed,&["recipe_id","frequency","assumption"],"seed")?;
    if text(&seed["assumption"],"seed.assumption")?.chars().count() > 512
    {
        return Err(Issue::at("E_RESOURCE","초기식의 사용자 가정은 512자 이하여야 합니다.","seed.assumption"));
    }
    let recipe = rows(&card["seed_recipes"]).iter().find(|recipe| recipe["id"] == seed["recipe_id"])
        .ok_or_else(|| Issue::at("E_UNSUPPORTED","카드에 없는 초기식입니다.","seed.recipe_id"))?;
    let frequency = normalize_quantity(&seed["frequency"],"frequency","seed.frequency")?;
    let hz = frequency["value_si"].as_f64().expect("명시 주파수 수량입니다.");
    if hz <= 0.0
    {
        return Err(Issue::at("E_UNIT","초기식 주파수는 양수여야 합니다.","seed.frequency"));
    }
    let ideal = recipe["id"] == "ideal_quarter_wave";
    if !ideal && hz != 2450000000.0
    {
        return Err(Issue::at("E_UNSUPPORTED","nWP008의 0.75 보정은 원문 2.45 GHz 조건에서만 제공합니다.","seed.frequency"));
    }
    if requested["length"] != json!({"source":"initial_estimate"})
    {
        return Err(Issue::at("E_SCHEMA","계산 길이를 사용하려면 length에 initial_estimate 선택을 명시하십시오.","explicit_inputs.length"));
    }
    let base = (C0/hz)*recipe["kappa"].as_f64().expect("공개 카드의 초기식 계수가 필요합니다.")/4.0;
    let value = base*(1.0+recipe["extension"].as_f64().expect("공개 카드의 조정 계수가 필요합니다."));
    let millimeters = value * 1000.0;
    if !millimeters.is_finite()
    {
        return Err(Issue::at("E_UNIT","초기 길이가 유한 수량 범위를 벗어납니다.","seed.frequency"));
    }
    if value <= 0.0
    {
        return Err(Issue::at("E_UNIT","초기 길이가 유효한 양수 범위를 벗어납니다.","seed.frequency"));
    }
    let length = quantity(value,"length","mm","estimated",
        json!(["RFAD-D0-3.4/EQ-003","RFAD-D0-3.4/EQ-004","NORDIC_NWP008/p.1-3/initial-estimate"]));
    let inputs = normalize_inputs(card,requested,Some(("length","initial_estimate",&length)))?;
    if !ideal && inputs["width"]["value_si"] != card["reference_inputs"]["width"]["quantity"]["value_si"]
    {
        return Err(Issue::at("E_UNSUPPORTED","nWP008 보정의 선폭 조건은 원문 1.5 mm입니다.","explicit_inputs.width"));
    }
    if inputs["offset_y"]["value_si"].as_f64().is_some_and(|origin| origin + value == origin)
    {
        return Err(Issue::at("E_GEOMETRY", "추정 길이를 더한 끝점이 배치 시작점과 같습니다.", "seed.frequency"));
    }
    let formatted = display_significant_number(millimeters, 9);
    Ok((inputs,json!({"schema":"rfad.initial-estimate/0.1","request":seed,"recipe":recipe,"frequency":frequency,"length":length,
        "c0_m_per_s":C0,"source_rounded_length_mm":23.0,"base_length_m":base,"conditions_verified":false,"evidence_state":"estimated_seed",
        "summary":format!("초기 추정 {formatted} mm / 조건 가정 / 공진/정합 해 아님 / 해석/수렴/실측 미검증")})))
}

/// @brief 목표의 명시 기준 주파수 또는 대역 중앙에서 자유공간 4분의 1 파장을 구한다.
pub(super) fn goal_quarter_wave(target: &Value) -> Option<(f64, &'static str, f64)>
{
    let band = &target["band"];
    let (frequency, source) = if let Some(reference) = band["reference"]["value_si"].as_f64()
    {
        (reference, "target_reference")
    }
    else
    {
        let start = band["start"]["value_si"].as_f64()?;
        let end = band["end"]["value_si"].as_f64()?;
        (start + (end - start) / 2.0, "band_midpoint")
    };
    if !frequency.is_finite() || frequency <= 0.0
    {
        return None;
    }
    Some((frequency, source, (C0 / 4.0) / frequency))
}

pub(super) fn generation(card: &Value, inputs: &Value, estimate: &Value) -> Value
{
    let literature = !card["reference_inputs"].is_null();
    let estimated = !estimate.is_null();
    let modified: Vec<_> = rows(&card["input_fields"]).iter().filter_map(|row| row["key"].as_str()).filter(|key| {
        let reference = &card["reference_inputs"][*key]["quantity"];
        !reference.is_null() && inputs[*key]["value_si"] != reference["value_si"] && (!estimated || *key != "length")
    }).collect();
    let (summary,source_kind,estimate_summary) = if estimated
    {
        let extra = if modified.is_empty() {String::new()} else {format!(" / 추가 수정: {}",modified.join(", "))};
        (format!("초기식의 추정 길이로 부분 기하 생성{extra}"),"estimated",estimate["summary"].as_str().unwrap_or_default())
    }
    else if literature
    {
        let (summary,source_kind) = if modified.is_empty() {("원문 치수 사용".into(),"reference")}
            else {(format!("원문 치수 수정: {}",modified.join(", ")),"modified")};
        (format!("부분 기하 생성 / {summary}"),source_kind,"초기 추정 미수행")
    }
    else
    {
        ("명시 기하 생성".into(),"not_applicable","초기 추정 미수행")
    };
    json!({"applies_to":"creation_inputs","geometry":{"status":if literature {"generated_partial"} else {"generated_explicit"},
        "source_dimensions":source_kind,"modified_fields":modified,"whole_board_reproduced":false},
        "initial_estimate":if estimated {"estimated_seed"} else {"not_performed"},"analysis":"not_performed","convergence":"not_established",
        "measurement":"not_verified","manufacturing":"not_verified",
        "summary":format!("{summary} / {estimate_summary} / 해석 미수행 / 수렴 미확립 / 실측 미검증 / 제조 미검증")})
}

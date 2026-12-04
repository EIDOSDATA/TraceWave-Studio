//! @brief 측정 변경의 원문, 입력 단위와 고정 자료의 범위를 검증한다.

use super::super::measurement_form::{EVIDENCE, SECTIONS};
use super::super::measurement_quantity::{parse_quantity, quantity_kind};
use super::super::measurement_record::RECORD_LIMIT;
use super::super::network_import::validate_source_json;
use super::{result_pin_input, result_source_input, uuid};
use crate::{Error, Result, canonical_bytes};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use time::{Date, OffsetDateTime, PrimitiveDateTime, UtcOffset, format_description::well_known::{Iso8601, Rfc3339}};
use uuid::Uuid;

const TOP_LEVEL: &[&str] = &["data_class","author","source_refs","uncertainty","external_processing","attachments","extra"];

pub(super) fn validate_name_reason(parameters: &Value) -> Result<()>
{
    let name = parameters["name"].as_str().ok_or(Error::Schema("측정 기록의 이름이 필요합니다."))?;
    if !(1..=256).contains(&name.chars().count()) || name.trim() != name || name.chars().any(char::is_control)
    {
        return Err(Error::Schema("이름은 앞뒤 공백과 제어 문자가 없는 1~256자여야 합니다."));
    }
    text(&parameters["reason"], 512)?;
    Ok(())
}

/// @brief 이전 기록을 복제하고 명시 입력 필드만 새 기록에 반영한다.
pub(super) fn record(id: Uuid, anchor: Value, stamp: &Value, parameters: &Value, previous: Option<&Value>, dataset: &Value)
    -> Result<Value>
{
    let mut record = previous.cloned().unwrap_or_else(|| {
        let mut initial = json!({"schema":"rfad.measurement-record/0.1","data_class":"unknown","author":null,
            "source_refs":[],"uncertainty":[],"external_processing":[],"attachments":[],"extra":{}});
        for (section, fields) in SECTIONS
        {
            initial[*section] = section_template(fields);
        }
        initial
    });
    record["id"] = json!(id);
    record["name"] = parameters["name"].clone();
    record["data_anchor"] = anchor;
    record["previous_record_id"] = previous.map_or(Value::Null, |old| old["id"].clone());
    record["created_at_utc"] = stamp.clone();
    record["reason"] = parameters["reason"].clone();
    apply_changes(&mut record, &parameters["changes"])?;
    validate_record(&record, dataset)?;
    Ok(record)
}

fn section_template(fields: &[(&str, &str, &str)]) -> Value
{
    let mut result = fields.iter().map(|(key, _, _)| ((*key).to_owned(),Value::Null)).collect::<Map<_, _>>();
    result.insert("source_refs".to_owned(), json!([]));
    Value::Object(result)
}

fn apply_changes(record: &mut Value, changes: &Value) -> Result<()>
{
    fields(changes, &["values","quantities"])?;
    bounded(changes, RECORD_LIMIT as usize)?;
    let values = change_map(&changes["values"])?;
    let quantities = change_map(&changes["quantities"])?;
    if values.keys().any(|key| quantities.contains_key(key))
    {
        return Err(Error::Schema("같은 측정 필드를 두 가지 입력으로 변경할 수 없습니다."));
    }
    for (path, value) in values
    {
        assign(record, path, value.clone())?;
    }
    for (path, value) in quantities
    {
        assign(record, path, normalize_quantity(path, value)?)?;
    }
    Ok(())
}

fn change_map(value: &Value) -> Result<&Map<String, Value>>
{
    value.as_object().filter(|map| map.len() <= 128)
        .ok_or(Error::Resource("측정 변경 필드는 종류별 128개 이내의 객체입니다."))
}

fn assign(record: &mut Value, path: &str, value: Value) -> Result<()>
{
    if TOP_LEVEL.contains(&path)
    {
        record[path] = value;
        return Ok(());
    }
    let (group, key) = path.split_once('.').ok_or(Error::Schema("알려진 측정 필드만 변경할 수 있습니다."))?;
    let (_, keys) = SECTIONS.iter().find(|(section, _)| *section == group)
        .filter(|(_, fields)| key == "source_refs" || fields.iter().any(|(field, _, _)| *field == key))
        .ok_or(Error::Schema("알려진 측정 필드만 변경할 수 있습니다."))?;
    if record[group].is_null()
    {
        record[group] = section_template(keys);
    }
    record[group][key] = value;
    Ok(())
}

fn normalize_quantity(path: &str, raw: &Value) -> Result<Value>
{
    if path == "uncertainty"
    {
        return normalize_uncertainties(raw);
    }
    let kind = quantity_kind(path)?;
    if raw.is_null()
    {
        return Ok(Value::Null);
    }
    let value = if kind == "frequency_range"
    {
        fields(raw, &["start","stop","evidence","source_refs"])?;
        normalize_range(&raw["start"], &raw["stop"])?
    }
    else
    {
        fields(raw, &["text","unit","evidence","source_refs"])?;
        parse_quantity(kind, &json!({"text":raw["text"],"unit":raw["unit"]}))?
    };
    Ok(json!({"value":value,"evidence":raw["evidence"],"source_refs":raw["source_refs"]}))
}

fn normalize_range(start: &Value, stop: &Value) -> Result<Value>
{
    let values = [start, stop].into_iter().map(|value| {
        if value.is_object()
        {
            parse_quantity("frequency_value", value)
        }
        else
        {
            Ok(value.clone())
        }
    }).collect::<Result<Vec<_>>>()?;
    if values.iter().any(|value| value.as_f64().is_none_or(|number| number < 0.0))
    {
        return Err(Error::Unit("주파수 범위의 양 끝을 명시하십시오."));
    }
    band(&Value::Array(values.clone()))?;
    Ok(Value::Array(values))
}

fn normalize_uncertainties(raw: &Value) -> Result<Value>
{
    let mut rows = list(raw, 32)?.to_vec();
    for row in &mut rows
    {
        if !row.is_object()
        {
            return Err(Error::Schema("불확도 표 항목이 객체여야 합니다."));
        }
        for key in ["value","coverage_factor","coverage_probability","degrees_of_freedom","repetitions"]
        {
            if row[key].as_object().is_some_and(|map| map.len() == 2 && map.contains_key("text") && map.contains_key("unit"))
            {
                row[key] = parse_quantity(quantity_kind(&format!("uncertainty.{key}"))?, &row[key])?;
            }
        }
        if let Some(scope) = row["scope"].as_object_mut()
        {
            if let Some(raw) = scope.get_mut("frequency_range_hz")
            {
                if raw.is_object()
                {
                    fields(raw, &["start","stop"])?;
                    *raw = normalize_range(&raw["start"], &raw["stop"])?;
                }
                else if raw.as_array().is_some_and(|value| value.len() == 2)
                {
                    *raw = normalize_range(&raw[0], &raw[1])?;
                }
            }
        }
    }
    Ok(Value::Array(rows))
}

fn validate_record(record: &Value, dataset: &Value) -> Result<()>
{
    choices(&record["data_class"], &["measurement","synthetic_fixture","unknown"])?;
    nullable_text(&record["author"])?;
    refs(&record["source_refs"])?;
    for (section, keys) in SECTIONS
    {
        let group = &record[*section];
        if group.is_null()
        {
            continue;
        }
        refs(&group["source_refs"])?;
        for (key, _, kind) in *keys
        {
            validate_leaf(&group[*key], kind, dataset)?;
        }
    }
    let mut seen = BTreeSet::new();
    for row in list(&record["uncertainty"], 32)?
    {
        validate_uncertainty(row, dataset)?;
        if !seen.insert(uuid(&row["id"])?)
        {
            return Err(Error::Conflict("불확도 항목 ID가 중복됩니다."));
        }
    }
    for (position, row) in list(&record["external_processing"], 32)?.iter().enumerate()
    {
        fields(row, &["name","tool","version","input_anchor","output_anchor","order","reference_plane_before",
            "reference_plane_after","uncertainty_notes","source_refs"])?;
        text(&row["name"], 4096)?;
        for key in ["tool","version","reference_plane_before","reference_plane_after","uncertainty_notes"]
        {
            nullable_text(&row[key])?;
        }
        if row["order"].as_u64() != Some(position as u64)
        {
            return Err(Error::Schema("외부 보정 순서는 목록의 명시 0 기반 순번입니다."));
        }
        for key in ["input_anchor","output_anchor"]
        {
            if !row[key].is_null()
            {
                validate_processing_anchor(&row[key])?;
            }
        }
        refs(&row["source_refs"])?;
    }
    for item in list(&record["attachments"], 16)?
    {
        fields(item, &["id","name","role","media_type","artifact"])?;
        uuid(&item["id"])?;
        text(&item["name"], 256)?;
        text(&item["media_type"], 128)?;
        choices(&item["role"], &["calibration","specimen","environment","processing","other"])?;
        artifact(&item["artifact"])?;
    }
    if !record["extra"].is_object()
    {
        return Err(Error::Schema("추가 원문 metadata는 object입니다."));
    }
    bounded(&record["extra"], 16 * 1024)?;
    bounded(record, RECORD_LIMIT as usize)
}

fn validate_processing_anchor(anchor: &Value) -> Result<()>
{
    match anchor["kind"].as_str()
    {
        Some("pinned_result") =>
        {
            fields(anchor, &["kind","source","pin"])?;
            result_source_input(&anchor["source"])?;
            result_pin_input(&anchor["pin"])
        }
        Some("network_artifact") =>
        {
            fields(anchor, &["kind","project_id","dataset_id","dataset","raw","normalized_hdf5"])?;
            uuid(&anchor["project_id"])?;
            uuid(&anchor["dataset_id"])?;
            artifact(&anchor["dataset"])?;
            artifact(&anchor["normalized_hdf5"])?;
            if !anchor["raw"].is_null()
            {
                artifact(&anchor["raw"])?;
            }
            Ok(())
        }
        _ => Err(Error::Unsupported("지원하지 않는 측정 원본 anchor입니다.")),
    }
}

fn validate_leaf(leaf: &Value, kind: &str, dataset: &Value) -> Result<()>
{
    if leaf.is_null()
    {
        return Ok(());
    }
    fields(leaf, &["value","evidence","source_refs"])?;
    choices(&leaf["evidence"], EVIDENCE)?;
    refs(&leaf["source_refs"])?;
    let value = &leaf["value"];
    if value.is_null()
    {
        return Ok(());
    }
    if leaf["evidence"] == "unknown"
    {
        return Err(Error::Schema("미정 근거에 확정 값을 넣을 수 없습니다."));
    }
    match kind
    {
        "text" => text(value, 4096)?,
        "datetime" =>
        {
            text(value, 128)?;
            datetime_offset(value.as_str().unwrap_or_default())?;
        }
        "positive_integer" => integer(value)?,
        "positive_number" => positive(value)?,
        "frequency_range" =>
        {
            band(value)?;
        }
        "ports" => ports(list(value, 2)?.iter(), dataset)?,
        "port_planes" =>
        {
            let planes = list(value, 2)?;
            for plane in planes
            {
                fields(plane, &["port_id","reference_plane"])?;
                nullable_text(&plane["reference_plane"])?;
            }
            ports(planes.iter().map(|plane| &plane["port_id"]), dataset)?;
        }
        "texts" => refs(value)?,
        "artifacts" =>
        {
            for item in list(value, 32)?
            {
                artifact(item)?;
            }
        }
        "power" | "temperature" | "humidity" => validate_unit_value(value, kind)?,
        _ => bounded(value, 16 * 1024)?,
    }
    Ok(())
}

fn validate_unit_value(value: &Value, kind: &str) -> Result<()>
{
    fields(value, &["number","unit"])?;
    let unit = value["unit"].as_str().ok_or(Error::Unit("측정 기록의 단위가 해당 값의 의미와 다릅니다."))?;
    let number = finite(&value["number"])?;
    let valid = match (kind, unit)
    {
        ("power", "dBm") => true,
        ("power", "W") | ("temperature", "K") => number >= 0.0,
        ("temperature", "degC") => number >= -273.15,
        ("humidity", "%") => (0.0..=100.0).contains(&number),
        ("humidity", "1") => (0.0..=1.0).contains(&number),
        _ => return Err(Error::Unit("측정 기록의 단위가 해당 값의 의미와 다릅니다.")),
    };
    if valid {Ok(())} else {Err(Error::Schema("측정 기록 값이 정의역 밖입니다."))}
}

fn validate_uncertainty(row: &Value, dataset: &Value) -> Result<()>
{
    fields(row, &["id","measurand","scope","form","scale","value","coverage_factor","coverage_probability",
        "distribution","estimation","degrees_of_freedom","correlation","method","repetitions","source_refs"])?;
    let measurand = &row["measurand"];
    fields(measurand, &["parameter_kind","row_port_id","column_port_id","representation"])?;
    choices(&measurand["parameter_kind"], &["S","Z","Y"])?;
    ports(std::iter::once(&measurand["row_port_id"]), dataset)?;
    ports(std::iter::once(&measurand["column_port_id"]), dataset)?;
    if measurand["parameter_kind"] != dataset["parameter_kind"]
    {
        return Err(Error::Conflict("자료와 불확도 대상의 행렬 종류가 다릅니다."));
    }
    choices(&measurand["representation"], &["real","imag","magnitude","magnitude_db","phase_deg"])?;
    choices(&row["form"], &["standard","combined_standard","expanded","unspecified"])?;
    choices(&row["scale"], &["absolute","relative","unspecified"])?;
    choices(&row["estimation"], &["type_a","type_b","unspecified"])?;
    if !row["value"].is_null()
    {
        fields(&row["value"], &["number","unit"])?;
        if finite(&row["value"]["number"])? < 0.0
        {
            return Err(Error::Schema("불확도 크기는 음수가 될 수 없습니다."));
        }
        let unit = match (measurand["representation"].as_str(), measurand["parameter_kind"].as_str())
        {
            (Some("magnitude_db"), _) => "dB",
            (Some("phase_deg"), _) => "deg",
            (_, Some("Z")) => "ohm",
            (_, Some("Y")) => "S",
            _ => "1",
        };
        let unit = if row["scale"] == "relative" {&["1","%"][..]} else {std::slice::from_ref(&unit)};
        if row["value"]["unit"].as_str().is_none_or(|value| !unit.contains(&value))
        {
            return Err(Error::Unit("불확도 단위와 대상 표현이 다릅니다."));
        }
    }
    for key in ["coverage_factor","degrees_of_freedom"]
    {
        if !row[key].is_null()
        {
            positive(&row[key])?;
        }
    }
    if !row["coverage_probability"].is_null()
    {
        let probability = finite(&row["coverage_probability"])?;
        if probability <= 0.0 || probability >= 1.0
        {
            return Err(Error::Schema("포함 확률은 0과 1 사이여야 합니다."));
        }
    }
    nullable_text(&row["distribution"])?;
    nullable_text(&row["method"])?;
    if !row["repetitions"].is_null()
    {
        integer(&row["repetitions"])?;
    }
    let correlation = &row["correlation"];
    fields(correlation, &["state","reference"])?;
    choices(&correlation["state"], &["unknown","declared_independent","documented"])?;
    if !correlation["reference"].is_null()
    {
        artifact(&correlation["reference"])?;
    }
    refs(&row["source_refs"])?;
    let scope = &row["scope"];
    fields(scope, &["frequency_range_hz","sample_indices"])?;
    if !scope["frequency_range_hz"].is_null()
    {
        band(&scope["frequency_range_hz"])?;
    }
    if !scope["sample_indices"].is_null()
    {
        let mut previous = None;
        for value in list(&scope["sample_indices"], 1001)?
        {
            let index = value.as_u64().filter(|index| *index < 1001 && previous.is_none_or(|prior| *index > prior))
                .ok_or(Error::Schema("불확도 표본 순번은 중복 없는 증가 정수입니다."))?;
            previous = Some(index);
        }
    }
    Ok(())
}

fn artifact(value: &Value) -> Result<()>
{
    fields(value, &["uri","bytes","sha256"])?;
    if !value["sha256"].as_str().is_some_and(crate::archive::valid_digest)
    {
        return Err(Error::Integrity("측정 원문의 정규 SHA-256이 필요합니다."));
    }
    text(&value["uri"], 1024)?;
    let uri = value["uri"].as_str().unwrap_or_default();
    if !uri.starts_with("projects/") || uri.split('/').count() < 4 || uri.contains(['\\', ':'])
        || uri.split('/').any(|part| matches!(part, "" | "." | ".."))
    {
        return Err(Error::Schema("자료 참조는 projects 아래의 정규 상대 경로여야 합니다."));
    }
    if value["bytes"].as_u64().is_none_or(|size| !(1..=8*1024*1024).contains(&size))
    {
        return Err(Error::Resource("자료 바이트 상한을 초과했습니다."));
    }
    Ok(())
}

fn refs(value: &Value) -> Result<()>
{
    for item in list(value, 32)?
    {
        text(item, 4096)?;
    }
    Ok(())
}

fn ports<'a>(values: impl Iterator<Item = &'a Value>, dataset: &Value) -> Result<()>
{
    let mut seen = BTreeSet::new();
    let original = list(&dataset["port_ids"], 32)?;
    for value in values
    {
        let id = uuid(value)?;
        if !original.contains(value) || !seen.insert(id)
        {
            return Err(Error::Conflict("선택한 자료에 없거나 중복된 포트 참조입니다."));
        }
    }
    Ok(())
}

fn band(value: &Value) -> Result<()>
{
    if value.as_array().is_none_or(|items| items.len() != 2)
    {
        return Err(Error::Schema("주파수 범위는 [하한, 상한] 두 값입니다."));
    }
    let lower = finite(&value[0])?;
    if lower < 0.0 || finite(&value[1])? < lower
    {
        return Err(Error::Schema("주파수 범위의 순서 또는 부호가 다릅니다."));
    }
    Ok(())
}

fn list(value: &Value, maximum: usize) -> Result<&[Value]>
{
    value.as_array().filter(|items| items.len() <= maximum).map(Vec::as_slice)
        .ok_or(Error::Resource("측정 기록 목록 상한 또는 형식이 다릅니다."))
}

fn fields(value: &Value, keys: &[&str]) -> Result<()>
{
    if value.as_object().is_none_or(|map| map.len() != keys.len() || keys.iter().any(|key| !map.contains_key(*key)))
    {
        return Err(Error::Schema("측정 기록의 입력 필드가 다릅니다."));
    }
    Ok(())
}

fn choices(value: &Value, allowed: &[&str]) -> Result<()>
{
    if value.as_str().is_none_or(|value| !allowed.contains(&value))
    {
        return Err(Error::Schema("측정 입력의 분류 값이 다릅니다."));
    }
    Ok(())
}

fn text(value: &Value, limit: usize) -> Result<()>
{
    if value.as_str().is_none_or(|value| value.trim().is_empty() || value.chars().count() > limit
        || value.chars().any(|character| character < ' '))
    {
        return Err(Error::Schema("제어 문자 없는 유한 문자열이 필요합니다."));
    }
    Ok(())
}

fn nullable_text(value: &Value) -> Result<()>
{
    if !value.is_null()
    {
        text(value, 4096)?;
    }
    Ok(())
}

fn integer(value: &Value) -> Result<()>
{
    if value.as_u64().is_none_or(|number| !(1..=1_000_000).contains(&number))
    {
        return Err(Error::Schema("횟수는 1~1000000 정수여야 합니다."));
    }
    Ok(())
}

fn finite(value: &Value) -> Result<f64>
{
    value.as_f64().filter(|number| number.is_finite()).ok_or(Error::Schema("유한 값이 필요합니다."))
}

fn positive(value: &Value) -> Result<()>
{
    if finite(value)? <= 0.0
    {
        return Err(Error::Schema("양의 유한 값이 필요합니다."));
    }
    Ok(())
}

fn bounded(value: &Value, limit: usize) -> Result<()>
{
    validate_source_json(value)?;
    if canonical_bytes(value)?.len() > limit
    {
        return Err(Error::Resource("측정 기록의 바이트 상한을 초과했습니다."));
    }
    Ok(())
}

/// @brief 명시 UTC offset 또는 원문에 시간대가 없다는 사실을 검증한다.
pub(super) fn datetime_offset(text: &str) -> Result<Option<UtcOffset>>
{
    if let Ok(stamp) = OffsetDateTime::parse(text, &Rfc3339).or_else(|_| OffsetDateTime::parse(text, &Iso8601::DEFAULT))
    {
        return Ok(Some(stamp.offset()));
    }
    let normalized = text.replace(' ', "T");
    if let Ok(stamp) = OffsetDateTime::parse(&normalized, &Rfc3339)
        .or_else(|_| OffsetDateTime::parse(&normalized, &Iso8601::DEFAULT))
    {
        return Ok(Some(stamp.offset()));
    }
    if PrimitiveDateTime::parse(&normalized, &Iso8601::DEFAULT).is_ok() || Date::parse(text, &Iso8601::DEFAULT).is_ok()
    {
        return Ok(None);
    }
    Err(Error::Schema("ISO 8601 날짜/시각이 필요합니다."))
}

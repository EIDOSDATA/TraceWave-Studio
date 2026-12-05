//! @brief 저장된 템플릿과 스윕, 목표의 현재 출처 표를 구성한다.

use super::{clip, rows, text};
use crate::project::{network_import::quantity::unit_scale, result_conditions::display_significant_number};
use crate::{Error, Result, canonical::catalog_bytes};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use uuid::Uuid;

/// @brief 목표 한 개 또는 세 종류의 채택 출처를 공개 계약의 순서와 개수로 표시한다.
pub(super) fn adopted(document: &Value, target: Option<Uuid>) -> Result<Vec<Value>>
{
    let targets = rows(&document["targets"]);
    if let Some(target) = target
    {
        let record = targets.iter().find(|row| row["id"] == json!(target))
            .ok_or(Error::Schema("현재 개정에서 목표를 찾지 못했습니다."))?;
        return Ok(vec![target_record(record)]);
    }
    let mut adopted = crate::project::template::project_evidence_records(document)?;
    let selections = rows(&document["extensions"]["rfad.sweep-selection"]["records"]);
    adopted.extend(selections[selections.len().saturating_sub(8)..].iter()
        .map(|row| sweep_record(row, &document["parameters"])));
    adopted.extend(targets.iter().take(8).map(target_record));
    Ok(adopted)
}

fn target_record(record: &Value) -> Value
{
    let criteria = rows(&record["criteria"]);
    let values: Vec<_> = criteria.iter().take(20).map(|item| {
        let limit = &item["limit"];
        let operator = match text(&item["operator"],"")
        {
            "le" => "<=",
            "ge" => ">=",
            other => other,
        };
        let value = if limit["value"].is_null()
        {
            "미정".to_owned()
        }
        else
        {
            format!("{operator} {} {}", display(&limit["value"]), text(&limit["unit"],""))
        };
        json!(["성능 기준",item["metric"],"저장한 목표",format!("{value} ({})",text(&limit["status"],""))])
    }).collect();
    let mut seen = BTreeSet::new();
    let source = rows(&record["source_refs"]).iter().chain(criteria.iter().flat_map(|row| rows(&row["limit"]["source_refs"])))
        .filter_map(Value::as_str).filter(|source| seen.insert(*source)).take(15)
        .map(|source| clip(source,320)).collect::<Vec<_>>().join("\n");
    json!({"label":format!("목표: {}",text(&record["name"],"")),"values":values,"source":source,
        "assumptions":"목표 입력을 표시합니다. 목표 평가 결과는 결과 작업 영역에서 확인합니다."})
}

fn sweep_record(record: &Value, parameters: &Value) -> Value
{
    let values: Vec<_> = rows(&record["values"]).iter().take(20).map(|row| {
        let id = text(&row["id"],"");
        let current = &parameters[id];
        json!([text(&current["name"],id),display(&row["before"]),display(&row["after"]),display(&current["quantity"])])
    }).collect();
    let ordinal = display(&record["calculated_ordinal"]);
    let source = format!("원본 개정 {}\n연구 {}\n후보 순서 {ordinal}\n채택 사유 {}\n채택 기록 SHA-256 {}",
        text(&record["source_revision_id"],""),text(&record["study_id"],""),text(&record["reason"],""),text(&record["record_hash"],""));
    json!({"label":format!("설계 스윕의 후보 {ordinal}"),"values":values,"source":source,
        "assumptions":"정해진 후보의 편집 사본입니다. 새 개정의 해석 및 측정은 별도입니다."})
}

/// @brief 수량과 짧은 좌표를 표시 문자열로 변환하여 기존 읽기 계약의 상태와 단위를 보존한다.
pub(in crate::project) fn display(value: &Value) -> String
{
    if value.is_null()
    {
        return "미정".to_owned();
    }
    if value.get("value_si").is_some() && value["status"].is_string()
    {
        let Some(si) = value["value_si"].as_f64() else {return "미정".to_owned();};
        let unit = text(&value["display_unit"],"");
        let scale = unit_scale(unit,text(&value["dimension"],""));
        let (converted, unit) = scale.map_or((si,"SI"),|scale| (si/scale,unit));
        return format!("{} {unit} / {}",display_significant_number(converted,12),text(&value["status"],""));
    }
    if let Some(items) = value.as_array().filter(|items| items.len() <= 3)
    {
        return items.iter().map(display).collect::<Vec<_>>().join(" / ");
    }
    clip(&value.as_str().map_or_else(|| representation(value),str::to_owned),320)
}

fn representation(value: &Value) -> String
{
    match value
    {
        Value::Null => "None".to_owned(),
        Value::Bool(value) => if *value {"True"} else {"False"}.to_owned(),
        Value::String(value) => quoted(value),
        Value::Number(_) => catalog_bytes(value).ok().and_then(|raw| String::from_utf8(raw).ok())
            .unwrap_or_else(|| value.to_string()),
        Value::Array(items) => format!("[{}]",items.iter().map(representation).collect::<Vec<_>>().join(", ")),
        Value::Object(items) => format!("{{{}}}",items.iter().map(|(key,value)| {
            format!("{}: {}",quoted(key),representation(value))
        }).collect::<Vec<_>>().join(", ")),
    }
}

fn quoted(value: &str) -> String
{
    let quote = if value.contains('\'') && !value.contains('"') {'"'} else {'\''};
    let mut result = String::from(quote);
    for item in value.chars()
    {
        match item
        {
            '\n' => result.push_str("\\n"),
            '\r' => result.push_str("\\r"),
            '\t' => result.push_str("\\t"),
            '\\' => result.push_str("\\\\"),
            character if character == quote =>
            {
                result.push('\\');
                result.push(character);
            }
            character if character.is_control() && u32::from(character) <= 0xff =>
                result.push_str(&format!("\\x{:02x}",u32::from(character))),
            character if character.is_control() => result.push_str(&format!("\\u{:04x}",u32::from(character))),
            character => result.push(character),
        }
    }
    result.push(quote);
    result
}

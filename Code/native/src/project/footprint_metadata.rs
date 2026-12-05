//! @brief 제조 원문의 소유권을 유지하고 풋프린트의 물리 수정 상태와 역명령을 연결한다.

use crate::{Error, Result};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use uuid::Uuid;

pub(super) const REPLAY: &str = "pcb.features.replay";

/// @brief 편집이 바꾼 소유 부품의 상태만 기록하며 기존 원본과 이력은 보존한다.
pub(super) fn update(before: &Value, after: &mut Value, restored: Option<&Value>) -> Result<Vec<Value>>
{
    if let Some(entries) = restored
    {
        return replay_metadata(after, entries);
    }
    let Some(footprints) = after["pcb"]["footprints"].as_array() else
    {
        return Ok(Vec::new());
    };
    let mut changes = Vec::new();
    for footprint in footprints
    {
        let Some(old) = rows(&before["pcb"]["footprints"]).iter().find(|row| row["id"] == footprint["id"]) else
        {
            continue;
        };
        let mut changed = false;
        for owned in rows(&old["members"])
        {
            let collection = owned["collection"].as_str().ok_or(Error::Schema("풋프린트 멤버 분류가 필요합니다."))?;
            let original = member(before, collection, &owned["id"]);
            let current = member(after, collection, &owned["id"]).ok_or_else(|| Error::Conflict(
                "소유한 멤버 삭제는 풋프린트의 명시 편집으로 처리하십시오.").at_field("pcb.footprints.members"))?;
            let from = original.map_or(Ok(Value::Null), |item| physical_value(before, item))?;
            let to = physical_value(after, current)?;
            changed |= from != to;
        }
        if changed && footprint["edit_state"] == "original"
        {
            let mut replacement = footprint.clone();
            replacement["edit_state"] = json!("locally_modified");
            changes.push(json!({"id": footprint["id"], "expected": footprint, "replacement": replacement}));
        }
    }
    replay_metadata(after, &json!(changes))
}

/// @brief 풋프린트 수정 상태의 변경이 있는 명령만 공개 보존 형식으로 감싼다.
pub(super) fn command(operation: Value, entries: Vec<Value>) -> Value
{
    if entries.is_empty()
    {
        return operation;
    }
    json!({"type": REPLAY, "payload": {"command": operation, "metadata": entries}})
}

pub(super) fn inverse(entries: &[Value]) -> Vec<Value>
{
    entries.iter().map(|row| json!({"id": row["id"], "expected": row["replacement"], "replacement": row["expected"]})).collect()
}

pub(super) fn split(operation: &Value) -> (&Value, Option<&Value>)
{
    if operation["type"] == REPLAY
    {
        (&operation["payload"]["command"], Some(&operation["payload"]["metadata"]))
    }
    else
    {
        (operation, None)
    }
}

pub(super) fn changed_ids(entries: &[Value]) -> Result<Vec<Uuid>>
{
    entries.iter().map(|row| Ok(serde_json::from_value(row["id"].clone())?)).collect()
}

fn replay_metadata(document: &mut Value, entries: &Value) -> Result<Vec<Value>>
{
    let entries = entries.as_array().filter(|rows| rows.len() <= 32)
        .ok_or_else(|| Error::Resource("풋프린트 이력 metadata 상한을 초과했습니다.").at_field("pcb.replay"))?;
    if entries.is_empty()
    {
        return Ok(Vec::new());
    }
    let saved = document["pcb"]["footprints"].as_array_mut()
        .ok_or_else(|| Error::Conflict("풋프린트 이력의 expected 원본이 다릅니다.").at_field("pcb.replay"))?;
    let mut seen = BTreeSet::new();
    for entry in entries
    {
        let id = entry["id"].as_str().ok_or(Error::Schema("풋프린트 이력에 식별자가 필요합니다."))?;
        if !seen.insert(id) || !saved.iter().any(|item| item["id"] == id && *item == entry["expected"])
        {
            return Err(Error::Conflict("풋프린트 이력의 expected 원본이 다릅니다.").at_field("pcb.replay"));
        }
        let mut proof = entry["expected"].clone();
        let editable = proof.as_object_mut().ok_or(Error::Schema("풋프린트 이력에는 전체 record 원본이 필요합니다."))?;
        editable.insert("edit_state".to_owned(), entry["replacement"]["edit_state"].clone());
        if proof != entry["replacement"] || !matches!(proof["edit_state"].as_str(), Some("original" | "locally_modified" | "custom"))
        {
            return Err(Error::Conflict("자동 수정 상태 이력은 다른 원본 필드를 바꿀 수 없습니다.").at_field("pcb.replay"));
        }
    }
    for entry in entries
    {
        let row = saved.iter_mut().find(|row| row["id"] == entry["id"]).expect("풋프린트 이력의 검증한 원본");
        *row = entry["replacement"].clone();
    }
    Ok(inverse(entries))
}

fn member<'a>(document: &'a Value, collection: &str, id: &Value) -> Option<&'a Value>
{
    let source = if collection == "geometry" { &document["geometry"] } else { &document["pcb"][collection] };
    rows(source).iter().find(|row| row["id"] == *id)
}

/// @brief 이름, 단위 표기와 출처를 건드리지 않고 참조가 실제 소비하는 SI 값의 변화를 읽는다.
pub(super) fn physical_value(document: &Value, value: &Value) -> Result<Value>
{
    match value
    {
        Value::Object(object) if object.len() == 1 && object.contains_key("parameter_id") =>
        {
            let id = value["parameter_id"].as_str().ok_or(Error::Schema("소유 멤버에 매개변수 식별자가 필요합니다."))?;
            let quantity = document["parameters"][id].get("quantity").filter(|quantity|
                quantity.get("value_si").is_some() && quantity.get("dimension").is_some())
                .ok_or(Error::Schema("소유 멤버의 원래 매개변수가 없습니다."))?;
            Ok(json!({"value_si": quantity["value_si"], "dimension": quantity["dimension"]}))
        }
        Value::Object(object) if object.contains_key("value_si") && object.contains_key("dimension") =>
            Ok(json!({"value_si": value["value_si"], "dimension": value["dimension"]})),
        Value::Object(object) =>
        {
            let fields = object.iter().filter(|(key,_)| !["name", "source_refs", "source_ref", "origin", "edit_state"].contains(&key.as_str()))
                .map(|(key, item)| Ok((key.clone(), physical_value(document, item)?))).collect::<Result<_>>()?;
            Ok(Value::Object(fields))
        }
        Value::Array(items) => Ok(Value::Array(items.iter().map(|item| physical_value(document, item)).collect::<Result<_>>()?)),
        _ => Ok(value.clone()),
    }
}

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

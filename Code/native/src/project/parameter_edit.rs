//! @brief 일반 매개변수의 수량, 표현식과 출처를 의존성 검증 뒤 같은 개정에 저장한다.

mod references;

pub(super) use references::{occupied, related_conductors};

use super::{Edit, EditTarget, NativeCommand, PendingEdit, Project, editable_archive_hash, external_key};
use super::design_sweep::expression::{ExpressionProblem, ParameterGraph, expression_record};
use super::network_import::quantity::unit_scale;
use super::design_edit::{check_count, copper};
use super::footprint_metadata;
use crate::{Error, MoveReceipt, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use uuid::Uuid;

const INVALIDATION: &[&str] = &["revision", "geometry", "physics", "network", "metrics", "assessment", "exports"];
const QUANTITY_KEYS: &[&str] = &["value_si", "dimension", "display_unit", "status", "source_refs"];

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ParameterKind
{
    Set,
    Expression,
    Remove,
}

impl ParameterKind
{
    pub(crate) const COMMANDS: &[&str] = &["parameter.set", "parameter.set_expression", "parameter.remove"];

    pub(crate) fn parse(name: &str) -> Option<Self>
    {
        match name
        {
            "parameter.set" => Some(Self::Set),
            "parameter.set_expression" => Some(Self::Expression),
            "parameter.remove" => Some(Self::Remove),
            _ => None,
        }
    }

    fn command(self) -> &'static str
    {
        match self
        {
            Self::Set => "parameter.set",
            Self::Expression => "parameter.set_expression",
            Self::Remove => "parameter.remove",
        }
    }

    fn keys(self) -> &'static [&'static str]
    {
        match self
        {
            Self::Set => &["id", "name", "quantity"],
            Self::Expression => &["id", "name", "expression", "bindings", "dimension", "display_unit"],
            Self::Remove => &["id"],
        }
    }
}

impl Project
{
    /// @brief 현재 개정의 파생값까지 확인하고 영수증, 원명령과 역명령을 보존한다.
    pub(super) fn commit_parameter(&mut self, mut edit: PendingEdit, expected: Uuid, kind: ParameterKind, payload: &Value)
        -> Result<MoveReceipt>
    {
        if let Some(receipt) = self.replay_or_check(edit.request_key, edit.command_id, expected, &edit.request_hash)?
        {
            return Ok(receipt);
        }
        let before = self.read_revision(expected)?;
        let id = parameter_id(kind, payload)?;
        let mut candidate = edit_parameter(&before, kind, payload, id)?;
        let refill = copper::propagate(&before, &mut candidate.document, copper::Trigger::Parameters)?;
        if !refill.changed.is_empty()
        {
            check_count(&candidate.document, "geometry")?;
        }
        let metadata = footprint_metadata::update(&before, &mut candidate.document, None)?;
        let undo_metadata = footprint_metadata::inverse(&metadata);
        candidate.changed_ids.splice(1..1, footprint_metadata::changed_ids(&metadata)?);
        for id in refill.changed
        {
            if !candidate.changed_ids.contains(&id)
            {
                candidate.changed_ids.push(id);
            }
        }
        let forward = copper::command(footprint_metadata::command(json!({"type": kind.command(), "payload": payload}), undo_metadata), refill.forward);
        let inverse = copper::command(footprint_metadata::command(candidate.inverse, metadata), refill.inverse);
        let invalidation = INVALIDATION.iter().map(|scope| (*scope).to_owned()).collect::<Vec<_>>();
        let mut history = self.edit_history().clone();
        history.record(Edit {
            before: expected, after: edit.revision_id, command_id: Some(edit.command_id),
            target: EditTarget::Archive { changed_ids: candidate.changed_ids.clone(), undo_changed_ids: None,
                undo_invalidation: invalidation.clone(), redo_invalidation: invalidation.clone() },
        });
        edit.changed_ids = candidate.changed_ids;
        edit.invalidation_set = Some(invalidation);
        edit.native_command = Some(NativeCommand::Parameter { forward, inverse, schema_migration: candidate.migration });
        self.commit_edit(candidate.document, edit, history)
    }

    /// @brief 동일 요청의 저장 형식 이관 정보는 최초 유효 응답에서 읽는다.
    pub(crate) fn committed_parameter_migration(&self, epoch: Uuid, key: &str) -> Result<Option<Value>>
    {
        let key = external_key(epoch, key)?;
        let record = self.state.receipts.get(&key).ok_or(Error::Integrity("매개변수 변경 영수증을 찾을 수 없습니다."))?;
        let Some(NativeCommand::Parameter {schema_migration, ..}) = &record.native_command
        else
        {
            return Err(Error::Integrity("매개변수 변경 명령이 다른 영수증에 연결됐습니다."));
        };
        Ok(schema_migration.clone())
    }
}

fn parameter_id(kind: ParameterKind, payload: &Value) -> Result<Uuid>
{
    if !fields(payload, kind.keys())
    {
        return Err(Error::Schema("매개변수 명령의 본문 필드가 다릅니다.").at_field("command.payload"));
    }
    payload["id"].as_str().and_then(|id| Uuid::parse_str(id).ok().filter(|key| key.to_string() == id))
        .ok_or_else(|| Error::Schema("매개변수 식별자는 표준 UUID여야 합니다.").at_field("command.payload.id"))
}

/// @brief 편집 사본에서 수식, 차원, 이름과 기존 설계 참조를 검증한다.
pub(crate) fn apply_parameter_archive(before: &Value, operation: &Value) -> Result<Value>
{
    let (base, refill) = copper::split(operation);
    let (inner, replay) = footprint_metadata::split(base);
    let kind = inner["type"].as_str().and_then(ParameterKind::parse).ok_or(Error::Unsupported("지원하지 않는 매개변수 명령입니다."))?;
    let payload = &inner["payload"];
    let id = parameter_id(kind, payload)?;
    let mut candidate = edit_parameter(before, kind, payload, id)?;
    if let Some(patches) = refill
    {
        copper::replay(before, &mut candidate.document, patches)?;
    }
    else
    {
        copper::propagate(before, &mut candidate.document, copper::Trigger::Parameters)?;
    }
    footprint_metadata::update(before, &mut candidate.document, replay)?;
    Ok(candidate.document)
}

pub(crate) fn is_parameter_archive(operation: &Value) -> bool
{
    let (base, _) = copper::split(operation);
    let (inner, _) = footprint_metadata::split(base);
    inner["type"].as_str().and_then(ParameterKind::parse).is_some()
}

struct ParameterEdit
{
    document: Value,
    changed_ids: Vec<Uuid>,
    inverse: Value,
    migration: Option<Value>,
}

fn edit_parameter(before: &Value, kind: ParameterKind, payload: &Value, id: Uuid) -> Result<ParameterEdit>
{
    let mut document = before.clone();
    let id_text = id.to_string();
    let parameters = document["parameters"].as_object_mut().ok_or(Error::Schema("매개변수 목록이 필요합니다."))?;
    let inverse = command_for(&before["parameters"], &id_text);
    if matches!(kind, ParameterKind::Remove)
    {
        if parameters.remove(&id_text).is_none()
        {
            return Err(Error::Schema("제거할 매개변수가 없습니다.").at_field("command.payload.id"));
        }
    }
    else
    {
        let name = payload["name"].as_str().filter(|text| !text.trim().is_empty() && text.chars().count() <= 256)
            .ok_or_else(|| Error::Schema("문자열이 비어 있거나 길이 제한을 위반했습니다.").at_field("command.payload.name"))?;
        if name.contains('\0')
        {
            return Err(Error::Schema("문자열 크기 또는 NUL 문자 규칙을 위반했습니다.").at_field("command.payload.name"));
        }
        if !parameters.contains_key(&id_text) && references::occupied(before, &id_text)
        {
            return Err(Error::at_path("E_SCHEMA", "매개변수 UUID가 key와 다르거나 충돌합니다.", &format!("parameters.{id}")));
        }
        if parameters.iter().any(|(key, row)| key != &id_text && row["name"] == name)
        {
            return Err(Error::at_path("E_CONFLICT", "매개변수 이름이 중복됩니다.", &format!("parameters.{id}.name")));
        }
        let mut parameter = json!({"id": id, "name": name});
        if matches!(kind, ParameterKind::Expression)
        {
            parameter["expression"] = expression_record(&payload["expression"], &payload["bindings"]).map_err(ExpressionProblem::into_edit_error)?;
            let dimension = payload["dimension"].as_str().unwrap_or_default();
            let unit = payload["display_unit"].as_str().unwrap_or_default();
            if unit_scale(unit, dimension).is_none()
            {
                return Err(Error::Unit("표시 단위와 물리 차원이 일치하지 않습니다.").at_field("command.payload.dimension"));
            }
            parameter["quantity"] = json!({"value_si": null, "dimension": dimension, "display_unit": unit, "status": "missing", "source_refs": []});
        }
        else
        {
            parameter["quantity"] = literal_quantity(&payload["quantity"])?;
        }
        parameters.insert(id_text.clone(), parameter);
    }
    let graph = ParameterGraph::parse(&document["parameters"]).map_err(ExpressionProblem::into_edit_error)?;
    let derived = graph.recalculate(&mut document["parameters"]).map_err(ExpressionProblem::into_edit_error)?;
    let mut changed = vec![id];
    for item in derived
    {
        let key: Uuid = item.parse().map_err(|_| Error::Schema("파생 매개변수의 UUID가 유효하지 않습니다."))?;
        if key != id
        {
            changed.push(key);
        }
    }
    references::validate(before, &document, &changed)?;
    super::constraints::validate(&document)?;
    let schema = "rfad.project/0.6";
    let migration = (before["schema_version"] != schema).then(||
        json!({"from": before["schema_version"], "to": schema, "original_revision": before["revision_id"]}));
    document["schema_version"] = json!(schema);
    Ok(ParameterEdit { document, changed_ids: changed, inverse, migration })
}

fn literal_quantity(raw: &Value) -> Result<Value>
{
    checked_quantity(raw, "command.payload.quantity")
}

/// @brief 이미 SI로 저장한 원본 수량을 새 입력값으로 재해석하지 않는다.
pub(super) fn checked_quantity(raw: &Value, path: &str) -> Result<Value>
{
    if !fields(raw, QUANTITY_KEYS)
    {
        return Err(Error::at_path("E_SCHEMA", "저장 수량의 필드가 다릅니다.", path));
    }
    let valid_refs = raw["source_refs"].as_array().is_some_and(|refs| refs.len() <= 128 && refs.iter().all(|reference| {
        reference.as_str().is_some_and(|reference| !reference.trim().is_empty() && reference.chars().count() <= 1024
            && reference.len() <= 4096 && !reference.contains('\0'))
    }));
    if !valid_refs
    {
        return Err(Error::at_path("E_SCHEMA", "출처 참조는 최대 128개 문자열 목록이어야 합니다.", &format!("{path}.source_refs")));
    }
    let unit = raw["display_unit"].as_str().unwrap_or_default();
    let dimension = raw["dimension"].as_str().unwrap_or_default();
    let numeric = matches!(raw["status"].as_str(), Some("user_entered" | "source_default" | "estimated"));
    let missing = matches!(raw["status"].as_str(), Some("missing" | "not_applicable" | "unsupported"));
    let number = raw["value_si"].as_f64().filter(|number| number.is_finite());
    if unit_scale(unit, dimension).is_none() || !(numeric && number.is_some() || missing && raw["value_si"].is_null())
    {
        return Err(Error::at_path("E_SCHEMA", "수량 차원, 입력 상태 또는 유한 SI 값이 유효하지 않습니다.", path));
    }
    let mut quantity = raw.clone();
    quantity["value_si"] = json!(number.map(|number| number + 0.0));
    Ok(quantity)
}

fn fields(value: &Value, keys: &[&str]) -> bool
{
    value.as_object().is_some_and(|fields| fields.len() == keys.len() && keys.iter().all(|key| fields.contains_key(*key)))
}

fn command_for(parameters: &Value, id: &str) -> Value
{
    let Some(parameter) = parameters.get(id) else
    {
        return json!({"type": "parameter.remove", "payload": {"id": id}});
    };
    let Some(record) = parameter.get("expression") else
    {
        return json!({"type": "parameter.set", "payload": parameter});
    };
    json!({"type": "parameter.set_expression", "payload": {"id": id, "name": parameter["name"],
        "expression": record["text"], "bindings": record["bindings"], "dimension": parameter["quantity"]["dimension"],
        "display_unit": parameter["quantity"]["display_unit"]}})
}

/// @brief 파생값 변경 순서와 직접 지정한 매개변수를 ZIP 복원 시 되살린다.
pub(crate) fn parameter_history_ids(before: &Value, after: &Value, operation: &Value) -> Result<Vec<Uuid>>
{
    let (base, _) = copper::split(operation);
    let (inner, replay) = footprint_metadata::split(base);
    let primary: Uuid = serde_json::from_value(inner["payload"]["id"].clone())?;
    let graph = ParameterGraph::parse(&after["parameters"]).map_err(ExpressionProblem::into_edit_error)?;
    let mut ids = vec![primary];
    if let Some(entries) = replay
    {
        let entries = entries.as_array().ok_or(Error::Integrity("복원할 풋프린트 이력의 형식이 다릅니다."))?;
        ids.extend(footprint_metadata::changed_ids(entries)?);
    }
    let mut seen: BTreeSet<_> = ids.iter().copied().collect();
    for id in graph.changed_in_order(&before["parameters"], &after["parameters"])
    {
        let id = Uuid::parse_str(id).map_err(|_| Error::Integrity("이력이 참조한 파생 매개변수 UUID가 유효하지 않습니다."))?;
        if seen.insert(id)
        {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// @brief 형식 이관 뒤 매개변수를 되돌려도 해당 개정은 지금의 저장 형식을 사용한다.
pub(super) fn parameter_history_schema(first: &Value, second: &Value) -> Result<Option<Value>>
{
    let (before, after) = if first["schema_version"] == "rfad.project/0.6" { (second, first) } else { (first, second) };
    if before["schema_version"] == after["schema_version"] || after["schema_version"] != "rfad.project/0.6"
    {
        return Ok(None);
    }
    let mut candidate = before.clone();
    candidate["schema_version"] = after["schema_version"].clone();
    candidate["parameters"] = after["parameters"].clone();
    candidate["geometry"] = after["geometry"].clone();
    candidate["extensions"] = after["extensions"].clone();
    if let Some(pcb) = after.get("pcb")
    {
        candidate["pcb"] = pcb.clone();
    }
    Ok((editable_archive_hash(&candidate)? == editable_archive_hash(after)?).then(|| after["schema_version"].clone()))
}

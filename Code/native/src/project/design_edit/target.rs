//! @brief 목표의 공간과 매개변수 제약에 독립 개정을 부여하고 원래 평가를 보존한다.

use super::{require_fields, rows, validate_strings, uuid};
use crate::project::{network_import::quantity::unit_scale, parameter_edit::checked_quantity};
use crate::{Error, Result};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use uuid::Uuid;

pub(in crate::project) const BOARD_LIMITS: [(&str, &str); 4] = [
    ("board_width_max", "기판 X 최대 크기"),
    ("board_height_max", "기판 Y 최대 크기"),
    ("board_diameter_max", "원형 기판 최대 지름"),
    ("board_thickness_max", "적층 전체 최대 두께"),
];
pub(super) const COMMAND: &str = "target.constraints.set";
pub(super) const INVALIDATION: &[&str] = &["revision", "design_checks", "metrics", "assessment", "exports"];

/// @brief 의도한 목표의 제약만 갱신하고 관찰·판정 및 다른 목표는 유지한다.
pub(super) fn edit(document: &mut Value, payload: &Value, revision: Option<Uuid>) -> Result<(Vec<Uuid>, Value)>
{
    require_fields(payload, &["target_id", "constraints"], &[], "command.payload")?;
    let id = uuid(&payload["target_id"], "command.payload.target_id")?;
    let key = id.to_string();
    let index = rows(&document["targets"]).iter().position(|row| row["id"] == key).ok_or_else(||
        Error::Conflict("제약을 편집할 목표가 없습니다.").at_field("command.payload.target_id"))?;
    let mut constraints = payload["constraints"].clone();
    if !constraints.is_null()
    {
        validate(document, &mut constraints, &format!("targets[{index}].constraints"))?;
    }
    let target = &mut document["targets"][index];
    let old = target["constraints"].clone();
    if constraints.is_null()
    {
        target.as_object_mut().ok_or(Error::Integrity("목표 원본의 형식이 다릅니다."))?.remove("constraints");
    }
    else
    {
        target["constraints"] = constraints;
    }
    target["revision_id"] = json!(revision.unwrap_or_else(Uuid::new_v4));
    Ok((vec![id], json!({"type":COMMAND,"payload":{"target_id":id,"constraints":old}})))
}

pub(super) fn archived_revision(document: &Value, payload: &Value) -> Result<Uuid>
{
    let target = rows(&document["targets"]).iter().find(|row| row["id"] == payload["target_id"])
        .ok_or(Error::Integrity("보존한 제약의 목표 개정이 없습니다."))?;
    uuid(&target["revision_id"], "target.revision_id")
}

/// @brief ZIP 이력이 연결될 때 내용이 같은 목표의 독립 개정만 비교 기준에 맞춘다.
pub(in crate::project) fn align_existing_revisions(document: &mut Value, current: &Value)
{
    for target in document.get_mut("targets").and_then(Value::as_array_mut).into_iter().flatten()
    {
        if let Some(live) = rows(&current["targets"]).iter().find(|item| item["id"] == target["id"])
            && same_definition(target, live)
        {
            target["revision_id"] = live["revision_id"].clone();
        }
    }
}

/// @brief 이력의 다른 객체 변경에서 목표 개정이 묵시적으로 바뀌지 않게 한다.
pub(in crate::project) fn revised_in_history(source: &Value, basis: &Value, changed: &[Uuid]) -> Vec<Uuid>
{
    changed.iter().copied().filter(|id| {
        let id = id.to_string();
        let revision = |doc: &Value| rows(&doc["targets"]).iter().find(|row| row["id"] == id)
            .map(|row| row["revision_id"].clone());
        revision(source) != revision(basis)
    }).collect()
}

/// @brief 실행 취소·다시 실행의 대상 목표만 새 독립 개정을 부여한다.
pub(in crate::project) fn renew_changed_revisions(document: &mut Value, current: &Value, changed: &[Uuid])
{
    for target in document.get_mut("targets").and_then(Value::as_array_mut).into_iter().flatten()
    {
        let live = rows(&current["targets"]).iter().find(|item| item["id"] == target["id"]);
        let edited = target["id"].as_str().and_then(|id| Uuid::parse_str(id).ok()).is_some_and(|id| changed.contains(&id));
        if edited
        {
            target["revision_id"] = json!(Uuid::new_v4());
        }
        else if let Some(live) = live.filter(|live| same_definition(target, live))
        {
            target["revision_id"] = live["revision_id"].clone();
        }
    }
}

fn same_definition(before: &Value, after: &Value) -> bool
{
    before.as_object().zip(after.as_object()).is_some_and(|(left, right)| {
        let definition = |(key, _): &(&String, &Value)| key.as_str() != "revision_id";
        left.iter().filter(definition).eq(right.iter().filter(definition))
    })
}

/// @brief 입력 재검사와 실제 적용에서 미정과 양수인 길이만 기판 한계로 허용한다.
pub(in crate::project) fn check_board_size(number: Option<f64>, field: &str) -> Result<()>
{
    if number.is_some_and(|value| value <= 0.0)
    {
        return Err(Error::at_path("E_UNIT", "공간 최대 크기는 양수 또는 미정이어야 합니다.", field));
    }
    Ok(())
}

/// @brief 수량이 양쪽 모두 주어진 경우에만 순서를 검사하고 같은 경계는 허용한다.
pub(in crate::project) fn check_parameter_order(minimum: Option<f64>, maximum: Option<f64>, path: &str) -> Result<()>
{
    if minimum.zip(maximum).is_some_and(|(lower, upper)| lower > upper)
    {
        return Err(Error::at_path("E_UNIT", "매개변수 하한이 상한보다 큽니다.", path));
    }
    Ok(())
}

pub(in crate::project) fn validate(document: &Value, constraints: &mut Value, field: &str) -> Result<()>
{
    let mut keys = BOARD_LIMITS.map(|(key, _)| key).to_vec();
    keys.extend(["parameter_bounds", "manufacturing_profile_id", "source_refs"]);
    require_fields(constraints, &keys, &[], field)?;
    validate_strings(&constraints["source_refs"], &format!("{field}.source_refs"))?;
    for (key, _) in BOARD_LIMITS
    {
        let field = format!("{field}.{key}");
        let number = quantity(&mut constraints[key], "length", &field)?;
        check_board_size(number, &field)?;
    }
    if !constraints["manufacturing_profile_id"].is_null()
    {
        let field = format!("{field}.manufacturing_profile_id");
        let id = uuid(&constraints["manufacturing_profile_id"], &field)?.to_string();
        if !rows(&document["manufacturing_profiles"]).iter().any(|profile| profile["id"] == id)
        {
            return Err(Error::at_path("E_CONFLICT", "제약이 참조한 제조 규칙이 없습니다.", &field));
        }
    }
    let bounds = constraints["parameter_bounds"].as_array_mut().filter(|rows| rows.len() <= 16)
        .ok_or_else(|| Error::at_path("E_RESOURCE", "목표별 매개변수 제약은 최대 16개입니다.", &format!("{field}.parameter_bounds")))?;
    let mut seen = BTreeSet::new();
    let mut previous = None;
    for (index, bound) in bounds.iter_mut().enumerate()
    {
        let path = format!("{field}.parameter_bounds[{index}]");
        require_fields(bound, &["parameter_id", "minimum", "maximum", "integer", "source_refs"], &[], &path)?;
        let id_path = format!("{path}.parameter_id");
        let id = uuid(&bound["parameter_id"], &id_path)?;
        let parameter = document["parameters"].get(id.to_string()).filter(|_| seen.insert(id))
            .ok_or_else(|| Error::at_path("E_CONFLICT", "매개변수 제약의 참조가 없거나 중복됩니다.", &id_path))?;
        if previous.is_some_and(|value| value > id)
        {
            return Err(Error::at_path("E_SCHEMA", "매개변수 제약은 UUID 오름차순이어야 합니다.", &format!("{field}.parameter_bounds")));
        }
        previous = Some(id);
        let dimension = parameter["quantity"]["dimension"].as_str().ok_or(Error::Unit("매개변수의 물리 차원이 없습니다."))?;
        if !bound["integer"].is_boolean() || bound["integer"] == true && dimension != "dimensionless"
        {
            return Err(Error::at_path("E_UNIT", "정수 제약은 무차원 매개변수에서만 지원합니다.", &format!("{path}.integer")));
        }
        let min = quantity(&mut bound["minimum"], dimension, &format!("{path}.minimum"))?;
        let max = quantity(&mut bound["maximum"], dimension, &format!("{path}.maximum"))?;
        check_parameter_order(min, max, &path)?;
        validate_strings(&bound["source_refs"], &format!("{path}.source_refs"))?;
    }
    Ok(())
}

fn quantity(raw: &mut Value, dimension: &str, field: &str) -> Result<Option<f64>>
{
    require_fields(raw, &["value_si", "dimension", "display_unit", "status", "source_refs"], &[], field)?;
    validate_strings(&raw["source_refs"], &format!("{field}.source_refs"))?;
    if raw["dimension"] != dimension || raw["display_unit"].as_str().and_then(|unit| unit_scale(unit, dimension)).is_none()
    {
        return Err(Error::at_path("E_UNIT", "필드의 물리 차원과 수량이 일치하지 않습니다.", field));
    }
    if !raw["value_si"].is_null() && !raw["value_si"].is_f64()
    {
        return Err(Error::at_path("E_SCHEMA", "저장된 SI 값은 float64여야 합니다.", field));
    }
    *raw = checked_quantity(raw, field).map_err(|_|
        Error::at_path("E_UNIT", "수량의 입력 상태 또는 유한 SI 값이 유효하지 않습니다.", field))?;
    Ok(raw["value_si"].as_f64())
}

//! @brief 기대 연결과 제조 규칙의 안정 ID 및 원본 출처를 검증해 저장한다.

use super::{require_fields, rows, uuid};
use crate::project::{network_import::quantity::unit_scale, parameter_edit::{checked_quantity, occupied}};
use crate::{Error, Result};
use serde_json::{Value, json};
use uuid::Uuid;

pub(super) const INVALIDATION: &[&str] = &["revision", "design_checks", "assessment", "exports"];
pub(in crate::project) const RULES: [(&str, &str, &str, bool); 6] = [
    ("minimum_width", "최소 도체 폭", "length", true),
    ("minimum_clearance", "다른 net의 최소 간격", "length", false),
    ("minimum_edge_clearance", "도체-기판 외곽 최소 거리", "length", false),
    ("minimum_tool_hole", "최소 공구 드릴 지름", "length", true),
    ("minimum_annular_ring", "공구 드릴 기준 최소 환형 링", "length", false),
    ("maximum_via_aspect_ratio", "최대 관통 비아 종횡비", "dimensionless", true),
];

#[derive(Clone, Copy)]
pub(crate) enum RuleKind
{
    Connection,
    Manufacturing,
}

impl RuleKind
{
    pub(super) fn name(self) -> &'static str
    {
        match self
        {
            Self::Connection => "connection",
            Self::Manufacturing => "manufacturing_profile",
        }
    }

    fn collection(self) -> &'static str
    {
        match self
        {
            Self::Connection => "connections",
            Self::Manufacturing => "manufacturing_profiles",
        }
    }

    fn limit(self) -> usize
    {
        match self
        {
            Self::Connection => 64,
            Self::Manufacturing => 8,
        }
    }
}

/// @brief 위반 가능성이 있는 설계도 저장하고 누락 참조나 성립하지 않는 규칙 입력만 거절한다.
pub(super) fn edit(document: &mut Value, rule: RuleKind, payload: &Value, set: bool) -> Result<(Vec<Uuid>, Value)>
{
    require_fields(payload, &[if set { "record" } else { "id" }], &[], "command.payload")?;
    let id = uuid(if set { &payload["record"]["id"] } else { &payload["id"] }, "command.payload.id")?;
    let key = id.to_string();
    let collection = rule.collection();
    let current = rows(&document[collection]);
    let previous = current.iter().find(|row| row["id"] == key);
    if previous.is_none() && set && (occupied(document, &key) || document["parameters"].get(&key).is_some()
        || rows(&document["targets"]).iter().any(|row| row["revision_id"] == key))
    {
        return Err(Error::Conflict("설계 규칙 UUID가 다른 객체와 충돌합니다.").at_field("command.payload.id"));
    }
    let mut candidates = current.iter().filter(|row| row["id"] != key).cloned().collect::<Vec<_>>();
    if set
    {
        candidates.push(payload["record"].clone());
        candidates.sort_by(|left, right| left["id"].as_str().cmp(&right["id"].as_str()));
        if candidates.len() > rule.limit()
        {
            return Err(Error::at_path("E_RESOURCE", "설계 규칙 collection 상한을 초과했습니다.", collection));
        }
        let changed_index = candidates.iter().position(|row| row["id"] == key).expect("추가한 설계 규칙");
        let field = format!("{collection}[{changed_index}]");
        validate(document, rule, &mut candidates[changed_index], &field)?;
    }
    else
    {
        if previous.is_none()
        {
            return Err(Error::Conflict("제거할 설계 규칙이 없습니다.").at_field("command.payload.id"));
        }
        if matches!(rule, RuleKind::Manufacturing)
            && let Some(index) = rows(&document["targets"]).iter().position(|row| row["constraints"]["manufacturing_profile_id"] == key)
        {
            return Err(Error::at_path("E_CONFLICT", "제약이 참조한 제조 규칙이 없습니다.",
                &format!("targets[{index}].constraints.manufacturing_profile_id")));
        }
    }
    let name = rule.name();
    let inverse = previous.map_or_else(|| json!({"type":format!("{name}.remove"), "payload":{"id":id}}),
        |record| json!({"type":format!("{name}.set"), "payload":{"record":record}}));
    document[collection] = json!(candidates);
    Ok((vec![id], inverse))
}

fn validate(document: &Value, rule: RuleKind, row: &mut Value, field: &str) -> Result<()>
{
    let specific = match rule
    {
        RuleKind::Connection => ["kind", "object_ids"],
        RuleKind::Manufacturing => ["version", "rules"],
    };
    require_fields(row, &["id", "name", "source_refs", specific[0], specific[1]], &[], field)?;
    check_rule_text(&row["name"], "name", &format!("{field}.name"))?;
    super::validate_strings(&row["source_refs"], &format!("{field}.source_refs"))?;
    match rule
    {
        RuleKind::Connection =>
        {
            if !matches!(row["kind"].as_str(), Some("connected" | "isolated" | "parasitic"))
            {
                return Err(Error::at_path("E_UNSUPPORTED", "지원하지 않는 연결 의도입니다.", &format!("{field}.kind")));
            }
            let field = format!("{field}.object_ids");
            let Some([first, second]) = row["object_ids"].as_array().map(Vec::as_slice) else
            {
                return Err(Error::at_path("E_SCHEMA", "연결 의도는 두 객체 또는 미정 참조를 지정합니다.", &field));
            };
            if !first.is_null() && first == second
            {
                return Err(Error::at_path("E_CONFLICT", "서로 다른 도체를 지정하십시오.", &field));
            }
            for object in [first, second].into_iter().filter(|object| !object.is_null())
            {
                let id = uuid(object, &field)?.to_string();
                if !rows(&document["geometry"]).iter().any(|item| item["id"] == id)
                {
                    return Err(Error::at_path("E_CONFLICT", "기대 연결이 없는 도체를 참조합니다.", &field));
                }
            }
        }
        RuleKind::Manufacturing =>
        {
            check_rule_text(&row["version"], "version", &format!("{field}.version"))?;
            let rules = &mut row["rules"];
            let names = RULES.map(|(name, _, _, _)| name);
            require_fields(rules, &names, &[], &format!("{field}.rules"))?;
            for (key, _, dimension, positive) in RULES
            {
                let field = format!("{field}.rules.{key}");
                let raw = &rules[key];
                if !raw.is_object() || raw.get("parameter_id").is_some()
                {
                    return Err(Error::at_path("E_SCHEMA", "제조 규칙에는 출처를 가진 literal Quantity가 필요합니다.", &field));
                }
                require_fields(raw, &["value_si", "dimension", "display_unit", "status", "source_refs"], &[], &field)?;
                super::validate_strings(&raw["source_refs"], &format!("{field}.source_refs"))?;
                let dimension_matches = raw["dimension"] == dimension && raw["display_unit"].as_str().and_then(|unit| unit_scale(unit, dimension)).is_some();
                if !dimension_matches
                {
                    return Err(Error::at_path("E_UNIT", "필드의 물리 차원과 수량이 일치하지 않습니다.", &field));
                }
                let quantity = checked_quantity(raw, &field).map_err(|_|
                    Error::at_path("E_UNIT", "수량의 입력 상태 또는 유한 SI 값이 유효하지 않습니다.", &field))?;
                if !raw["value_si"].is_null() && !raw["value_si"].is_f64()
                {
                    return Err(Error::at_path("E_SCHEMA", "저장된 SI 값은 float64여야 합니다.", &field));
                }
                if let Some(number) = quantity["value_si"].as_f64()
                {
                    check_manufacturing_range(number, dimension, positive, &field)?;
                }
                rules[key] = quantity;
            }
        }
    }
    Ok(())
}

/// @brief 저장 문서와 편집 초안에 같은 SI 거리 상한과 규칙별 영 허용 조건을 적용한다.
pub(in crate::project) fn check_manufacturing_range(number: f64, dimension: &str, positive: bool, field: &str) -> Result<()>
{
    if number < 0.0 || (positive && number == 0.0)
    {
        return Err(Error::at_path("E_UNIT", "제조 규칙의 수치 범위가 유효하지 않습니다.", field));
    }
    if dimension == "length" && number > 2000.0
    {
        return Err(Error::at_path("E_RESOURCE", "기본 DRC의 거리 한계를 초과했습니다.", field));
    }
    Ok(())
}

/// @brief 규칙 이름과 자료 개정의 원문 길이 및 공백을 실제 입력 위치와 함께 검증한다.
pub(in crate::project) fn check_rule_text(value: &Value, key: &str, field: &str) -> Result<()>
{
    let limit = match key
    {
        "name" => 256,
        "version" => 128,
        _ => return Err(Error::at_path("E_SCHEMA", "규칙의 문자열 항목을 확인하십시오.", field)),
    };
    if value.as_str().is_none_or(|text| text.trim().is_empty() || text.chars().count() > limit || text.contains('\0'))
    {
        return Err(Error::at_path("E_SCHEMA", "설계 문자열이 유효하지 않습니다.", field));
    }
    Ok(())
}

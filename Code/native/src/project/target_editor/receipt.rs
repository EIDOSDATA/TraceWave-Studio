//! @brief 접수 당시의 두 원본에서 목표 정의의 추가·수정·삭제와 실제 변경 대상을 확인한다.

use super::{PROFILE, REMOVE, SET, domain, uuid};
use crate::{Error, Result};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

/// @brief 목표 제약 편집과 목표 정의 편집은 다른 명령이다.
pub(in crate::project) fn is_definition(command: &Value) -> bool
{
    matches!(command["type"].as_str(), Some(SET | REMOVE))
}

/// @brief 한 목표의 이름이나 배열 순서가 달라져도 같은 식별자로 대조한다.
fn index(document: &Value) -> Result<BTreeMap<Uuid, &Value>>
{
    let mut targets = BTreeMap::new();
    let Some(items) = document.get("targets") else
    {
        return Ok(targets);
    };
    for item in items.as_array().ok_or_else(invalid)?
    {
        let id = uuid(&item["id"], "target_id").map_err(|_| invalid())?;
        if targets.insert(id, item).is_some()
        {
            return Err(invalid());
        }
    }
    Ok(targets)
}

/// @brief 과거 수량과 매개변수 참조를 현재 편집 규칙으로 다시 적용하지 않고 보존 명령과 직접 비교한다.
fn definition(id: Uuid, target: Option<&Value>) -> Result<Value>
{
    match target
    {
        Some(row) => Ok(json!({"type": SET, "payload": {"target": domain::without_revision(row)?}})),
        None => Ok(json!({"type": REMOVE, "payload": {"id": id}})),
    }
}

/// @brief 확인되지 않은 대상이나 명령 내용은 성공 표에 전달하지 않는다.
fn invalid() -> Error
{
    Error::Integrity("목표 편집 영수증이 입력 개정 또는 적용 개정의 목표와 일치하지 않습니다.")
}

/// @brief 같은 목표의 정방향·역방향 명령과 단일 변경 ID를 대조하고 다른 목표가 그대로인지 확인한다.
pub(in crate::project) fn verified_receipt(
    before: &Value, after: &Value, forward: &Value, inverse: &Value,
    metadata: Option<&Value>, changed_ids: &[Uuid],
) -> Result<Value>
{
    let [id] = changed_ids else
    {
        return Err(invalid());
    };
    let mut previous = index(before)?;
    let mut current = index(after)?;
    let old = previous.remove(id);
    let new = current.remove(id);
    if old == new || previous != current || *forward != definition(*id, new)? || *inverse != definition(*id, old)?
    {
        return Err(invalid());
    }
    let operation = if new.is_some() { "set" } else { "remove" };
    if let Some(editor) = metadata
        && (editor["profile"] != PROFILE || editor["target_id"] != id.to_string() || editor["operation"] != operation)
    {
        return Err(invalid());
    }
    let action = match (old, new)
    {
        (None, Some(_)) => "create",
        (Some(_), Some(_)) => "update",
        (Some(_), None) => "remove",
        (None, None) => return Err(invalid()),
    };
    Ok(json!({
        "id": id, "action": action,
        "before": old.and_then(|target| target["name"].as_str()),
        "after": new.and_then(|target| target["name"].as_str()),
    }))
}

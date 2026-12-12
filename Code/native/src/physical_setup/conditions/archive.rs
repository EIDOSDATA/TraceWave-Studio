//! @brief 설치 조건과 시나리오를 같은 보존 명령으로 기록하고 양방향으로 검증한다.

use super::{EXTENSION, KEY, Section, identity, model, record, replace, store, validate};
use crate::project::editable_archive_hash;
use crate::{Error, Result};
use serde_json::{Value, json};
use uuid::Uuid;

pub(crate) const COMMAND: &str = "tracewave.installation_conditions.edit";

/// @brief 지정한 시나리오의 원본과 조건만 교체해 목적 개정 전체가 재현되는지 확인한다.
/// @details 조건의 null은 해당 시나리오의 확장 키가 없다는 의미다. 개별 항목의 미정값은 객체 안에 남긴다.
fn direction(source: &Value, target: &Value, id: Uuid) -> Result<Value>
{
    let mut setup = model(source)?;
    let row = match record(&model(target)?, Section::Scenario, Some(id))
    {
        Err(Error::Conflict(_)) => Value::Null,
        result => result?,
    };
    let fields = target["extensions"][EXTENSION].get(id.to_string());
    if fields == source["extensions"][EXTENSION].get(id.to_string())
    {
        return Err(Error::Integrity("보존할 시나리오의 설치 조건이 변경되지 않았습니다."));
    }
    let mut reconstructed = source.clone();
    replace(&mut setup, Section::Scenario, Some(id), row.clone())?;
    store(&mut reconstructed, id, fields)?;
    validate(&reconstructed, &setup)?;
    reconstructed["extensions"][KEY] = setup;
    if editable_archive_hash(&reconstructed)? != editable_archive_hash(target)?
    {
        return Err(Error::Integrity("설치 조건과 해당 시나리오 외의 변경이 보존 개정에 포함됐습니다."));
    }
    Ok(json!({"type": COMMAND, "payload": {"record_id": id, "record": row, "conditions": fields}}))
}

/// @brief 설치 조건의 변경은 시나리오 이름만 복원하는 공개 물리 구성 명령과 구분한다.
pub(crate) fn commands(before: &Value, after: &Value, id: Uuid) -> Result<(Value, Value)>
{
    Ok((direction(before, after, id)?, direction(after, before, id)?))
}

/// @brief 원본 두 개정에서 복원한 명령과 ZIP 색인의 명령 쌍, 접수 ID를 대조한다.
pub(crate) fn verify(before: &Value, after: &Value, command_id: Uuid, entry: &Value) -> Result<()>
{
    let id = identity(&entry["command"]["payload"]["record_id"])?;
    let (mut forward, inverse) = commands(before, after, id)?;
    forward["command_id"] = json!(command_id);
    if forward != entry["command"] || inverse != entry["inverse_command"]
    {
        return Err(Error::Integrity("설치 조건의 원명령 또는 역명령이 봉인 개정과 다릅니다."));
    }
    Ok(())
}

#[cfg(test)]
mod tests
{
    use super::*;
    use crate::physical_setup::PROFILE;

    /// @brief 다른 시나리오의 수정, 숨겨진 설계 변경과 역명령의 조건 변조를 거절한다.
    #[test]
    fn conditions_archive_rejects_unrelated_changes_and_tampered_inverse()
    {
        let id = Uuid::from_u128(1);
        let other = Uuid::from_u128(2);
        let mut before = json!({"metadata": {}, "extensions": {}});
        before["extensions"][KEY] = json!({
            "schema": PROFILE, "stack": null, "active_scenario_id": id, "parts": [], "surfaces": [],
            "scenarios": [
                {"id": id, "name": "설치 A", "source_refs": []},
                {"id": other, "name": "설치 B", "source_refs": []},
            ],
        });
        let mut after = before.clone();
        let fields = json!({"environment": {"value": "실내", "source_refs": ["사용자 입력"]}});
        store(&mut after, id, Some(&fields)).unwrap();
        let (mut forward, inverse) = commands(&before, &after, id).unwrap();
        let command_id = Uuid::new_v4();
        forward["command_id"] = json!(command_id);
        let mut entry = json!({"command": forward, "inverse_command": inverse});
        verify(&before, &after, command_id, &entry).unwrap();
        entry["inverse_command"]["payload"]["conditions"] = fields.clone();
        assert!(matches!(verify(&before, &after, command_id, &entry), Err(Error::Integrity(_))));
        let mut unrelated = after.clone();
        unrelated["metadata"]["name"] = json!("다른 설계");
        assert!(matches!(commands(&before, &unrelated, id), Err(Error::Integrity(_))));
        store(&mut after, other, Some(&fields)).unwrap();
        assert!(matches!(commands(&before, &after, id), Err(Error::Integrity(_))));
    }
}

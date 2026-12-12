//! @brief 설치 조건은 공개 시나리오의 세 필드를 유지하고 시나리오 ID별 확장으로 보관한다.

use super::*;

/// @brief 존재하는 시나리오와 대응하는 값만 허용하며 과거 인라인 원본과의 충돌을 거절한다.
pub(crate) fn validate_extension(document: &Value, setup: &Value) -> Result<()>
{
    let Some(extension) = document["extensions"].get(EXTENSION) else
    {
        return Ok(());
    };
    let rows = extension.as_object().filter(|map| (1..=16).contains(&map.len()))
        .ok_or(Error::Schema("설치 조건 확장의 시나리오 수가 유효하지 않습니다."))?;
    let scenarios = super::super::rows(setup, "scenarios")?;
    for (id, fields) in rows
    {
        let row = scenarios.iter().find(|row| row["id"] == *id)
            .ok_or(Error::Schema("설치 조건을 참조하는 시나리오가 없습니다."))?;
        if identity(&row["id"])?.to_string() != *id || row.get(CONDITIONS).is_some()
        {
            return Err(Error::Integrity("시나리오 ID가 다르거나 설치 조건 원본이 두 곳에 있습니다."));
        }
        validation::check_fields(fields)?;
    }
    Ok(())
}

/// @brief 검토·편집에 쓰는 사본에서만 두 저장 형식을 같은 구조로 읽는다.
pub(super) fn scenario_record(document: &Value, setup: &Value, id: Uuid) -> Result<Value>
{
    let mut row = record(setup, Section::Scenario, Some(id))?;
    if let Some(fields) = document["extensions"][EXTENSION].get(id.to_string())
    {
        row[CONDITIONS] = fields.clone();
    }
    validate_scenario(&row)?;
    Ok(row)
}

/// @brief 해당 ID의 조건만 치환한다. 마지막 시나리오를 제거하면 비어 있는 확장을 남기지 않는다.
pub(crate) fn store(document: &mut Value, id: Uuid, conditions: Option<&Value>) -> Result<()>
{
    let extensions = document["extensions"].as_object_mut()
        .ok_or(Error::Schema("프로젝트 확장 원본이 없습니다."))?;
    if let Some(fields) = conditions
    {
        validation::check_fields(fields)?;
        let entries = extensions.entry(EXTENSION).or_insert_with(|| json!({})).as_object_mut()
            .ok_or(Error::Schema("설치 조건 확장은 객체여야 합니다."))?;
        entries.insert(id.to_string(), fields.clone());
    }
    else if let Some(extension) = extensions.get_mut(EXTENSION)
    {
        let entries = extension.as_object_mut().ok_or(Error::Schema("설치 조건 확장은 객체여야 합니다."))?;
        entries.remove(&id.to_string());
        if entries.is_empty()
        {
            extensions.remove(EXTENSION);
        }
    }
    Ok(())
}

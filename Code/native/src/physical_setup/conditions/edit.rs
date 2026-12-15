//! @brief 선택한 시나리오의 명시 입력만 수정하고 출처와 변경 이유를 보존한다.

use super::*;

/// @brief 한 시나리오만 복제해 수정하며 명시하지 않은 필드와 다른 원본은 유지한다.
pub(crate) fn prepare(document: &Value, input: &Value) -> Result<SetupUpdate>
{
    if document["schema_version"] != "rfad.project/0.6"
    {
        return Err(Error::Version("현재 저장 형식의 개정에서 설치 조건을 편집할 수 있습니다."));
    }
    let scenario = identity(&input["record_id"])?;
    let reason = validation::reason(&input["reason"])?;
    let changes = input["changes"].as_object()
        .ok_or(Error::Schema("설치 조건의 변경 항목이 필요합니다."))?;
    let mut setup = model(document)?;
    let previous = storage::scenario_record(document, &setup, scenario)?;
    let mut updated = previous.clone();
    for (key, value) in changes
    {
        if key == "name"
        {
            updated["name"] = json!(validation::name(value)?);
            continue;
        }
        check_value(key, value)?;
        let entry = &previous[CONDITIONS][key];
        let original = &entry["value"];
        if original == value || (value.is_object() && original["number"].as_f64() == value["number"].as_f64())
        {
            continue;
        }
        updated[CONDITIONS][key] = json!({
            "value": value, "source_refs": add_source(&entry["source_refs"], reason)?,
        });
    }
    if updated == previous
    {
        return Err(Error::Conflict("변경할 설치 조건이 없습니다."));
    }
    if !previous["source_refs"].is_array()
    {
        return Err(Error::Schema("설치 시나리오의 기존 입력 출처 목록을 확인하십시오."));
    }
    updated["source_refs"] = add_source(&previous["source_refs"], reason)?;
    let fields = updated.as_object_mut().ok_or(Error::Schema("시나리오는 객체여야 합니다."))?.remove(CONDITIONS);
    replace(&mut setup, Section::Scenario, Some(scenario), updated)?;
    let mut edited = document.clone();
    store(&mut edited, scenario, fields.as_ref())?;
    validate(&edited, &setup)?;
    edited["extensions"][KEY] = setup;
    Ok(SetupUpdate
    {
        document: edited,
        changed_ids: vec![scenario],
        invalidation: invalidation(false),
        reason: reason.to_owned(),
    })
}

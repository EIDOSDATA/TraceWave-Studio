//! @brief 국부 격자의 원본 목록과 데스크톱에서 새로 편집한 규칙의 참조를 대조한다.

use super::rows;
use crate::project::{canvas_scene::labels, solver_condition_settings::validate_local_mesh};
use crate::{Error, Result, canonical_hash, physical_setup};
use serde_json::{Value, json};

/// @brief 급전과 전자기 모델에 포함된 비아 및 개구를 저장 순서와 원래 식별자로 반환한다.
pub(super) fn list(document: &Value) -> Result<Vec<Value>>
{
    let mut targets: Vec<_> = rows(&document["ports"]).iter().map(|row|
    {
        json!({"kind":"port","id":row["id"],"name":row["name"]})
    }).collect();
    let geometry = rows(&document["geometry"]);
    let names = labels(geometry)?;
    for row in geometry.iter().filter(|row| row["kind"] == "via" && row["include_in_em"] == true)
    {
        let id = row["id"].as_str().unwrap_or_default();
        targets.push(json!({"kind":"via","id":id,"name":names.get(id)}));
    }
    let model = physical_setup::model(document)?;
    for row in rows(&model["surfaces"]).iter().filter(|row| row["include_in_em"] == true
        && matches!(row["kind"].as_str(), Some("solder_mask" | "coverlay" | "adhesive" | "bondply" | "coating")))
    {
        let name = row["name"].as_str().unwrap_or_default();
        for (index, opening) in rows(&row["openings"]).iter().enumerate()
        {
            targets.push(json!({"kind":"surface_opening","id":row["id"],"opening_sha256":canonical_hash(opening)?,
                "name":format!("{name}의 개구 {}", index + 1)}));
        }
    }
    Ok(targets)
}

/// @brief 변경하지 않은 과거 규칙은 그대로 두고 편집한 규칙만 현재 원본에 연결할 수 있는지 확인한다.
pub(super) fn validate_edits(document: &Value, previous: &Value, rules: &[Value]) -> Result<()>
{
    validate_local_mesh(&json!(rules))?;
    let targets = list(document)?;
    let mut retained: Vec<_> = rows(previous).iter().collect();
    for (index, rule) in rules.iter().enumerate()
    {
        if let Some(position) = retained.iter().position(|old| *old == rule)
        {
            retained.swap_remove(position);
            continue;
        }
        if rule["kind"] == "gap"
        {
            continue;
        }
        let mut matches = targets.iter().filter(|target|
        {
            target["kind"] == rule["kind"] && target["id"] == rule["object_id"]
        }).peekable();
        if matches.peek().is_none()
        {
            return Err(Error::at_path("E_CONFLICT", "저장 개정에서 국부 격자 대상을 다시 선택하십시오.",
                &format!("settings.local_mesh[{index}].object_id")));
        }
        if rule["kind"] == "surface_opening" && !matches.any(|target| target["opening_sha256"] == rule["opening_sha256"])
        {
            return Err(Error::at_path("E_CONFLICT", "선택한 표면층에서 원문과 같은 개구를 다시 선택하십시오.",
                &format!("settings.local_mesh[{index}].opening_sha256")));
        }
    }
    Ok(())
}

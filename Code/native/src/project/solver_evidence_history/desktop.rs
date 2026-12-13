//! @brief 도체의 화면 이력에만 당시 표시 이름, 기록된 사유와 양쪽 개정의 원본 채택 해시를 덧붙인다.

use super::{CommandLink, NativeCommand, Project, Result, Uuid, Value, json, shape};

#[cfg(test)]
mod tests;

/// @brief 해당 변경의 편집기에 저장된 사유만 사용하고 대상 명령의 사유를 취소 사유로 복제하지 않는다.
fn reason(link: Option<&CommandLink<'_>>) -> Option<String>
{
    let text = match link?
    {
        CommandLink::Original { record, .. } =>
        {
            if !record["history_action"].is_null()
            {
                return None;
            }
            let mut recorded = ["pcb_import", "precision_editor", "pcb_editor", "design_rules_editor"]
                .into_iter().filter_map(|key| record[key]["reason"].as_str());
            let value = recorded.next()?;
            if recorded.next().is_some()
            {
                return None;
            }
            value
        }
        CommandLink::Live(record) =>
        {
            if record.history_action.is_some()
            {
                return None;
            }
            match record.native_command.as_ref()?
            {
                NativeCommand::PcbImport { reason, .. } => reason.as_str(),
                NativeCommand::PcbFeatures { editor, .. } | NativeCommand::Precision { editor, .. }
                    | NativeCommand::Design { design_rules_editor: Some(editor), .. } => editor["reason"].as_str()?,
                _ => return None,
            }
        }
    };
    (!text.trim().is_empty()).then(|| text.to_owned())
}

/// @brief 부모 구간 순번은 실제로 조사한 간격이다. 변경 횟수나 프로젝트 개정 번호와 구분한다.
pub(super) fn context(
    before: &Value, after: &Value, id: Uuid, position: usize, command: Option<&CommandLink<'_>>,
) -> Result<Value>
{
    let name = |document: &Value| shape(document, id).and_then(|shape| shape.get("name")).cloned();
    let old_hash = Project::geometry_adoption_hash(before, id)?;
    let new_hash = Project::geometry_adoption_hash(after, id)?;
    Ok(json!({
        "geometry_id":id, "position":position, "reason":reason(command),
        "before_name":name(before), "after_name":name(after), "modified_at":after["metadata"]["modified_at"],
        "before_origin_hash":old_hash, "after_origin_hash":new_hash,
    }))
}

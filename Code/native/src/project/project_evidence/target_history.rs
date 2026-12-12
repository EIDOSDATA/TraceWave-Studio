//! @brief 목표 정의와 목표 제약을 편집한 명령에서 각각 당시 사유와 작업을 찾는다.

use super::{NativeCommand, ReceiptRecord};
use serde_json::Value;

#[cfg(test)]
mod tests;

/// @brief 현재 개정의 선택 정보로 과거 사유를 추정하지 않고 같은 목표에 속한 편집 기록만 반환한다.
pub(super) fn editor<'a>(
    kind: &str,
    target: &str,
    archived: Option<&'a Value>,
    live: Option<&'a ReceiptRecord>,
) -> Option<&'a Value>
{
    let native = live.and_then(|record| record.native_command.as_ref());
    if kind == "target.constraints.set"
    {
        let metadata = match (archived, native)
        {
            (Some(record), _) => record.get("design_rules_editor")?,
            (None, Some(NativeCommand::Design { design_rules_editor: Some(editor), .. })) => editor,
            _ => return None,
        };
        let selection = &metadata["selection"];
        if matches!(selection["section"].as_str(), Some("target" | "parameter"))
            && selection["target_id"].as_str() == Some(target)
        {
            return Some(metadata);
        }
        return None;
    }
    match (archived, native)
    {
        (Some(record), _) => record.get("target_editor"),
        (None, Some(NativeCommand::TargetEditor { metadata, .. })) => Some(metadata),
        _ => None,
    }
}

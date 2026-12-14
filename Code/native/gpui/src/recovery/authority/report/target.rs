//! @brief 명령 ID와 목표 ID를 구분하고 삭제한 대상은 입력 개정의 이름으로 표시한다.

use super::{Value, text};

/// @brief 이름이 달라진 경우에만 이전 이름을 더하고 사용자 원문과 부호를 보존한다.
pub(super) fn rows(target: &Value) -> Vec<(&'static str, &'static str, String)>
{
    let (action, label, name) = match target["action"].as_str()
    {
        Some("create") => ("추가", "추가한 목표", &target["after"]),
        Some("update") => ("수정", "적용한 목표", &target["after"]),
        Some("remove") => ("삭제", "삭제한 목표", &target["before"]),
        _ => return Vec::new(),
    };
    let mut rows = vec![
        ("edit-authority-target-action", "목표 편집", action.to_owned()),
        ("edit-authority-target-id", "목표 ID", text(&target["id"])),
    ];
    if target["action"] == "update" && target["before"] != target["after"]
    {
        rows.push(("edit-authority-target-before", "이전 이름", text(&target["before"])));
    }
    rows.push(("edit-authority-target-name", label, text(name)));
    rows
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 삭제한 목표와 같은 이름의 다른 객체를 혼동하지 않고 보존한 ID와 이름을 읽는다.
    #[test]
    fn removal_shows_the_original_name_and_identity()
    {
        let removed = json!({"action": "remove", "id": "a", "before": " 원래 목표 A/B ", "after": null});
        let fields = rows(&removed);
        assert_eq!(fields.len(), 3);
        assert_eq!(fields[0].2, "삭제");
        assert_eq!(fields[1].2, "a");
        assert_eq!(fields[2].1, "삭제한 목표");
        assert_eq!(fields[2].2, " 원래 목표 A/B ");
    }

    /// @brief 이름 변경과 수량만 바뀐 경우를 구분하고 새 목표에는 이전 이름을 만들지 않는다.
    #[test]
    fn only_renamed_targets_have_a_previous_name()
    {
        let mut target = json!({"action": "create", "id": "a", "before": null, "after": "목표"});
        assert_eq!(rows(&target).len(), 3);
        target["action"] = json!("update");
        target["before"] = json!("목표");
        assert_eq!(rows(&target).len(), 3);
        target["before"] = json!("이전 목표");
        let fields = rows(&target);
        assert_eq!(fields[2].2, "이전 목표");
        assert_eq!(fields[3].2, "목표");
    }
}

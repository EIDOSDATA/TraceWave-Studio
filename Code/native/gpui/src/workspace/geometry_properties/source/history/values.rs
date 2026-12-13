//! @brief 사유나 출처를 새로 추정하지 않고 선별한 부모 구간과 해당 시점의 작업을 표시한다.

use super::*;

/// @brief 부모를 조사한 범위와 실제로 선택할 수 있는 변경 건수를 구별한다.
pub(super) fn range(page: &Value) -> String
{
    let (Some(start), Some(count)) = (page["offset"].as_u64(), page["examined"].as_u64()) else
    {
        return "부모 구간을 확인하지 못했습니다.".to_owned();
    };
    let caption = if count == 0
    {
        "비교한 부모 개정 없음".to_owned()
    }
    else
    {
        format!("최신순 부모 구간 {}–{}", start + 1, start + count)
    };
    let state = match page["status"].as_str()
    {
        Some("complete") => "최초 개정 도달",
        Some("continued") => "이전 구간 있음",
        Some("unavailable") => "부모 원문 필요",
        Some("limited") => "조회 한도 도달 · 더 이른 이력 미확인",
        _ => "조회 상태 미정",
    };
    format!("{caption} · 도체 변경 {}건 · {state}", rows(&page["rows"]).len())
}

/// @brief 취소와 다시 실행도 원래 동작과 분리된 독립 명령이다.
pub(super) fn action(change: &Value) -> &'static str
{
    match change["history_action"]["direction"].as_str()
    {
        Some("undo") => "되돌리기",
        Some("redo") => "다시 실행",
        Some(_) => "이력 동작 미정",
        None if change["action"] == "added" => "도체 생성",
        None if change["action"] == "removed" => "도체 제거",
        None if matches!(rows(&change["fields"]), [key] if key == "name") => "표시 이름 변경",
        None => "도체 편집",
    }
}

/// @brief 현재 개정의 해시를 과거에 대입하지 않고 같은 행의 전후 채택 사본만 비교한다.
pub(super) fn origin(change: &Value) -> &'static str
{
    let context = &change["desktop"];
    if !context.is_object()
    {
        return "미확인";
    }
    match (context["before_origin_hash"].as_str(), context["after_origin_hash"].as_str())
    {
        (Some(before), Some(after)) if before == after => "유지",
        (Some(_), Some(_)) => "사본 변경",
        (None, Some(_)) if change["action"] == "added" => "생성 및 보존",
        (None, Some(_)) => "변경 후 기록",
        (Some(_), None) => "변경 전만 기록",
        (None, None) => "채택 기록 없음",
    }
}

/// @brief 요약은 짧게 두고 상세와 복사 정보에는 원래 필드 및 원문 해시를 유지한다.
pub(super) fn summary(change: &Value) -> String
{
    let fields = rows(&change["fields"]);
    if change["action"] == "removed"
    {
        return "제거됨".to_owned();
    }
    if let Some(name) = change["after"]["name"].as_str()
    {
        if fields.len() == 1 || change["action"] == "added"
        {
            return name.to_owned();
        }
        return format!("{name} 외 {}개", fields.len().saturating_sub(1));
    }
    match fields
    {
        [key] if key == "include_in_export" => match change["after"]["include_in_export"].as_bool()
        {
            Some(true) => "내보내기 포함".to_owned(),
            Some(false) => "내보내기 제외".to_owned(),
            None => "내보내기 미정".to_owned(),
        },
        [key] => format!("{} 변경", text(key)),
        _ => format!("{}개 필드 변경", fields.len()),
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 사본이 없던 시점과 다른 사본을 동일한 원본으로 표시하지 않는다.
    #[test]
    fn adopted_hash_tracks_each_revision_pair()
    {
        let mut row = json!({"action":"added","desktop":{"before_origin_hash":null,"after_origin_hash":"a"}});
        assert_eq!(origin(&row), "생성 및 보존");
        row["desktop"]["before_origin_hash"] = json!("a");
        assert_eq!(origin(&row), "유지");
        row["desktop"]["after_origin_hash"] = json!("b");
        assert_eq!(origin(&row), "사본 변경");
        row["desktop"] = Value::Null;
        assert_eq!(origin(&row), "미확인");
    }

    /// @brief 변경이 없는 구간에 더 이른 이력이 있으면 전체 이력이 끝났다고 표시하지 않는다.
    #[test]
    fn empty_page_and_undo_are_not_a_new_edit()
    {
        let page = json!({"offset":12,"examined":12,"rows":[],"status":"continued"});
        assert_eq!(range(&page), "최신순 부모 구간 13–24 · 도체 변경 0건 · 이전 구간 있음");
        let row = json!({"fields":["name"],"after":{"name":"원래 이름"},"history_action":{"direction":"undo"}});
        assert_eq!(action(&row), "되돌리기");
        assert_eq!(summary(&row), "원래 이름");
    }
}

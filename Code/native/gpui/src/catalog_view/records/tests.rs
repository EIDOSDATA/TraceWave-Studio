//! @brief 검색 행 이동은 현재 페이지에 한정하고 원문과 연결된 적층을 구별한다.

use super::{PAGE_LIMIT, destination, selected};
use serde_json::json;

/// @brief 중간 행이 빠진 짧은 결과와 양 끝에서 화면에 표시된 순번만 반환한다.
#[test]
fn navigate_only_visible_records()
{
    let items = [json!({"id":"a"}), json!({}), json!({"id":"c"})];
    assert_eq!(destination(&items, 0, "down"), Some(2));
    assert_eq!(destination(&items, 2, "up"), Some(0));
    assert_eq!(destination(&items, 0, "up"), Some(0));
    assert_eq!(destination(&items, 2, "down"), Some(2));
    assert_eq!(destination(&items, 1, "down"), None);
    assert_eq!(destination(&[], 0, "down"), None);
}

/// @brief 첫 행과 마지막 행까지 이동해도 원문 열기와 편집 키를 대신 처리하지 않는다.
#[test]
fn keep_activation_and_filter_keys_separate()
{
    let items = vec![json!({"id":"a"}); PAGE_LIMIT];
    assert_eq!(destination(&items, 3, "home"), Some(0));
    assert_eq!(destination(&items, 3, "end"), Some(PAGE_LIMIT - 1));
    for key in ["enter", "space", "tab", "escape", "left", "right", "한"]
    {
        assert_eq!(destination(&items, 3, key), None);
    }
}

/// @brief 같은 제조사 표라도 적층 목록에서만 부모 ID를 선택으로 사용한다.
#[test]
fn linked_template_preserves_stack_selection()
{
    let detail = json!({"item":{"id":"template","stackup_id":"stack"}});
    assert!(selected(&detail, 0, "stack"));
    assert!(selected(&detail, 4, "template"));
    assert!(!selected(&detail, 4, "stack"));
    assert!(!selected(&detail, 0, "other"));
}

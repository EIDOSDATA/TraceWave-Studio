//! @brief 배치와 편집 조건에 따른 도구 탐색의 순서와 경계를 검증한다.

use super::{Action, ORDER, Tool, destination};

/// @brief 선택한 도체의 수치 입력부터 확대까지 화면에 놓인 순서로 양방향 순환한다.
#[test]
fn toolbar_wraps_in_visual_order()
{
    let sequence = [
        Action::Select, Action::Create(Tool::Line), Action::Create(Tool::Arc), Action::Coordinates,
        Action::Fit, Action::Snap, Action::Unit, Action::Smaller, Action::Larger,
    ];
    for (index, &action) in sequence.iter().enumerate()
    {
        let next = sequence[(index + 1) % sequence.len()];
        assert_eq!(destination(action, "right", false, |_| true), Some(next));
        assert_eq!(destination(next, "left", false, |_| true), Some(action));
    }
}

/// @brief 선택 전의 좌표 안내와 편집 중의 읽기 전용 단위는 탐색에서 빠진다.
#[test]
fn toolbar_skips_hidden_commands_and_keeps_boundaries()
{
    let unselected = |item| item != Action::Coordinates;
    let arc = Action::Create(Tool::Arc);
    assert_eq!(destination(arc, "right", false, unselected), Some(Action::Fit));
    assert_eq!(destination(Action::Fit, "left", false, unselected), Some(arc));
    let editing = |item| matches!(item, Action::Fit | Action::Smaller | Action::Larger);
    assert_eq!(destination(Action::Fit, "right", false, editing), Some(Action::Smaller));
    assert_eq!(destination(Action::Larger, "right", false, editing), Some(Action::Fit));
    assert_eq!(destination(Action::Smaller, "home", false, editing), Some(Action::Fit));
    assert_eq!(destination(Action::Fit, "end", false, editing), Some(Action::Larger));
    assert_eq!(destination(Action::Unit, "left", false, editing), None);
}

/// @brief 창의 키보드 이동과 보조키 명령을 도구 선택으로 바꾸지 않는다.
#[test]
fn toolbar_leaves_other_keys_to_the_window()
{
    for action in ORDER
    {
        for key in ["tab", "enter", "escape", "f11"]
        {
            assert_eq!(destination(action, key, false, |_| true), None);
        }
        assert_eq!(destination(action, "right", true, |_| true), None);
        assert_eq!(destination(action, "home", false, |_| false), None);
    }
}

//! @brief 명령 실행과 창 전환을 일으킨 키가 새 입력에서도 연이어 동작하지 않도록 한다.

use gpui::{App, KeyDownEvent, Window};

/// @brief 방향키와 일반 편집 키의 반복은 유지하고 적용·취소만 새 누름으로 제한한다.
fn repeated_action(key: &str, held: bool) -> bool
{
    held && matches!(key, "escape" | "enter")
}

/// @brief 본창에서 명령 목록이 사라진 직후에도 자식 편집기에 반복 입력이 전달되지 않게 한다.
pub(crate) fn guard_repeat(event: &KeyDownEvent, _: &mut Window, cx: &mut App)
{
    if repeated_action(&event.keystroke.key, event.is_held)
    {
        cx.stop_propagation();
    }
}

/// @brief 첫 확정과 취소는 허용하고 키를 놓기 전에는 새 입력에서 다시 처리하지 않는다.
#[test]
fn one_press_cannot_submit_or_cancel_a_second_editor()
{
    for key in ["enter", "escape"]
    {
        assert!(!repeated_action(key, false));
        assert!(repeated_action(key, true));
    }
}

/// @brief 목록 탐색과 커서 이동, 지우기, 문자 입력은 반복할 수 있다.
#[test]
fn normal_editing_and_navigation_can_repeat()
{
    for key in ["up", "down", "left", "right", "tab", "backspace", "delete", "a", "한"]
    {
        assert!(!repeated_action(key, true));
    }
}

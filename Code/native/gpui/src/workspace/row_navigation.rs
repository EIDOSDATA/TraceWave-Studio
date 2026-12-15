//! @brief 문제표와 작업·이벤트 목록에서 현재 페이지 안의 행 초점만 옮긴다.

use super::{FocusTarget, Workspace};
use gpui::{Context, KeyDownEvent, Window};

/// @brief 화면에 배치된 행에만 이동 키를 적용하며 선택과 실행은 원래 행의 명령에 맡긴다.
pub(super) fn move_focus(
    targets: &[FocusTarget], count: usize, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Workspace>,
)
{
    let modifiers = event.keystroke.modifiers;
    let key = event.keystroke.key.as_str();
    if modifiers.alt || modifiers.control || modifiers.platform || modifiers.shift
        || !matches!(key, "up" | "down" | "home" | "end")
    {
        return;
    }
    let rows = &targets[..count.min(targets.len())];
    let Some(index) = rows.iter().position(|target| target.handle().is_focused(window)) else
    {
        return;
    };
    if let Some(next) = destination(index, rows.len(), key)
    {
        rows[next].focus(window, cx);
    }
    cx.stop_propagation();
}

/// @brief 키보드로 행만 탐색할 때는 상세 선택을 바꾸거나 작업을 실행하지 않는다.
fn destination(index: usize, count: usize, key: &str) -> Option<usize>
{
    if index >= count
    {
        return None;
    }
    match key
    {
        "up" => index.checked_sub(1),
        "down" if index + 1 < count => Some(index + 1),
        "home" => Some(0),
        "end" => count.checked_sub(1),
        _ => None,
    }
}

#[cfg(test)]
mod tests
{
    use super::destination;

    /// @brief 빈 표와 마지막 페이지의 앞뒤에서 다른 행을 선택하거나 실행하지 않는다.
    #[test]
    fn navigation_stays_on_the_visible_page()
    {
        assert_eq!(destination(0, 0, "end"), None);
        assert_eq!(destination(0, 2, "down"), Some(1));
        assert_eq!(destination(1, 2, "up"), Some(0));
        assert_eq!(destination(1, 2, "down"), None);
        assert_eq!(destination(0, 2, "up"), None);
        assert_eq!(destination(0, 2, "end"), Some(1));
        assert_eq!(destination(1, 2, "home"), Some(0));
        assert_eq!(destination(0, 2, "enter"), None);
        assert_eq!(destination(0, 1, "space"), None);
        assert_eq!(destination(1, 1, "home"), None);
        assert_eq!(destination(6, 7, "end"), Some(6));
        assert_eq!(destination(6, 8, "end"), Some(7));
    }
}

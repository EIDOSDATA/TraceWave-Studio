//! @brief 왼쪽 단추 편집과 가운데 단추 화면 이동이 겹친 입력은 확정하지 않는다.

use super::{BoardEdit, Workspace};
use gpui::{Context, MouseButton, MouseUpEvent, Window};

/// @brief 단추를 놓은 뒤에 오는 클릭까지 같은 누름의 판정을 유지한다.
#[derive(Default)]
pub(super) struct Buttons
{
    left: bool,
    middle: bool,
    allow_click: bool,
}

impl Buttons
{
    /// @brief 두 번째 단추를 누르면 먼저 시작한 동작과 뒤따르는 클릭을 모두 무효화한다.
    fn press(&mut self, button: MouseButton) -> bool
    {
        match button
        {
            MouseButton::Left => self.left = true,
            MouseButton::Middle => self.middle = true,
            _ => return false,
        }
        self.allow_click = self.left && !self.middle;
        !(self.left && self.middle)
    }

    /// @brief 단추를 놓는 순서와 관계없이 다음 단독 조작을 받을 수 있게 한다.
    pub(super) fn release(&mut self, button: MouseButton)
    {
        match button
        {
            MouseButton::Left => self.left = false,
            MouseButton::Middle => self.middle = false,
            _ => {}
        }
    }
}

impl BoardEdit
{
    /// @brief 좌표 입력을 시작한 뒤 이전 누름에서 도착한 클릭이 입력 중인 점을 덮지 않게 한다.
    pub(in crate::workspace) fn cancel_pending_click(&mut self)
    {
        self.buttons.allow_click = false;
    }

    /// @brief 선이나 원호의 점 추가와 단자 선택은 단독 왼쪽 클릭에만 허용한다.
    pub(in crate::workspace) fn accepts_click(&self) -> bool
    {
        self.buttons.allow_click
    }
}

impl Workspace
{
    /// @brief 단추가 겹쳤을 때 편집 미리보기와 이동을 끝내고 저장 개정은 유지한다.
    pub(super) fn press_board_button(&mut self, button: MouseButton, cx: &mut Context<Self>) -> bool
    {
        if !self.board_edit.buttons.press(button)
        {
            self.cancel_board_drag(cx);
            cx.stop_propagation();
            return false;
        }
        true
    }

    /// @brief 키보드로 전환하면 GPUI가 도면 안의 놓기도 바깥 놓기로 보낸다.
    /// @details 직전 포인터가 그대로이고 가려지지 않은 도면에 놓았을 때만 기존 확정 검사를 거친다.
    pub(in crate::workspace) fn release_after_key(
        &mut self, event: &MouseUpEvent, hitbox: Option<gpui::Hitbox>, window: &mut Window, cx: &mut Context<Self>,
    )
    {
        if window.last_input_was_keyboard()
            && let Some(drag) = &self.board_edit.drag
            && drag.cycled && drag.position == event.position
            && hitbox.is_some_and(|area| area.is_hovered_at(event.position, window))
        {
            self.end_board_drag(event, window, cx);
            return;
        }
        self.release_outside_board(event, window, cx);
    }

    /// @brief 캔버스 밖에서 놓아도 단추 상태가 다음 입력에 남지 않게 한다.
    pub(in crate::workspace) fn release_outside_board(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>)
    {
        self.board_edit.buttons.release(event.button);
        self.cancel_board_drag(cx);
    }
}

#[cfg(test)]
mod tests
{
    use super::{BoardEdit, Buttons, MouseButton};

    /// @brief 숫자 입력 전부터 눌려 있던 단추의 클릭만 취소하고 다음 단독 클릭은 정상 처리한다.
    #[test]
    fn coordinate_entry_cancels_only_the_pending_click()
    {
        let mut edit = BoardEdit::default();
        assert!(edit.buttons.press(MouseButton::Left));
        edit.cancel_pending_click();
        edit.buttons.release(MouseButton::Left);
        assert!(!edit.accepts_click());
        assert!(edit.buttons.press(MouseButton::Left));
        edit.buttons.release(MouseButton::Left);
        assert!(edit.accepts_click());
    }

    /// @brief 두 단추의 누름과 해제 순서 네 가지 모두 혼합 클릭을 버리고 다음 왼쪽 클릭을 허용한다.
    #[test]
    fn mixed_buttons_never_commit_a_click()
    {
        let left = MouseButton::Left;
        let middle = MouseButton::Middle;
        for (first, second) in [(left, middle), (middle, left)]
        {
            for (up, last) in [(left, middle), (middle, left)]
            {
                let mut buttons = Buttons::default();
                assert!(buttons.press(first));
                assert!(!buttons.press(second));
                buttons.release(up);
                assert!(!buttons.allow_click);
                buttons.release(last);
                assert!(!buttons.allow_click);
                assert!(buttons.press(left));
                buttons.release(left);
                assert!(buttons.allow_click);
            }
        }
    }
}

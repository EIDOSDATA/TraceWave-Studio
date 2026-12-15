//! @brief 도면과 3D 형상이 각각 독립된 상태로 왼쪽 클릭과 가운데 단추의 겹침을 처리한다.

use gpui::MouseButton;

/// @brief 단추를 놓은 뒤에 오는 클릭까지 같은 누름의 판정을 유지한다.
#[derive(Default)]
pub(crate) struct Buttons
{
    left: bool,
    middle: bool,
    allow_click: bool,
}

impl Buttons
{
    /// @brief 두 번째 단추를 누르면 먼저 시작한 동작과 뒤따르는 클릭을 모두 무효화한다.
    pub(crate) fn press(&mut self, button: MouseButton) -> bool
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
    pub(crate) fn release(&mut self, button: MouseButton)
    {
        match button
        {
            MouseButton::Left => self.left = false,
            MouseButton::Middle => self.middle = false,
            _ => {}
        }
    }

    /// @brief 누름 뒤 다른 명령을 시작했을 때 남은 클릭으로 선택이나 좌표가 바뀌지 않게 한다.
    pub(crate) fn cancel_click(&mut self)
    {
        self.allow_click = false;
    }

    /// @brief 혼합 누름이나 명령 전환 없이 시작한 왼쪽 클릭만 허용한다.
    pub(crate) fn accepts_click(&self) -> bool
    {
        self.allow_click
    }
}

#[cfg(test)]
mod tests
{
    use super::{Buttons, MouseButton};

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
                assert!(!buttons.accepts_click());
                buttons.release(last);
                assert!(!buttons.accepts_click());
                assert!(buttons.press(left));
                buttons.release(left);
                assert!(buttons.accepts_click());
            }
        }
    }
}

//! @brief 해석 화면의 탭을 포인터, 키보드와 접근성 명령으로 선택한다.

use super::Workspace;
use crate::workspace::{FocusTarget, control_frame_base};
use gpui::{AccessibleAction, Context, Div, Role, Window, prelude::*, px, rgb};

/// @brief 탭에 초점만 옮길 때는 기존 선택을 유지하고 가려진 부분만 표시한다.
pub(super) struct SectionTab
{
    id: &'static str,
    label: &'static str,
    order: isize,
    focus: FocusTarget,
}

impl SectionTab
{
    pub(super) fn new(
        id: &'static str, label: &'static str, order: isize, window: &mut Window, cx: &mut Context<Workspace>,
    ) -> Self
    {
        Self { id, label, order, focus: FocusTarget::new(order, window, cx) }
    }

    /// @brief 가려진 탭의 중앙을 클릭하면 다른 컨트롤이 반응할 수 있어 접근성 선택은 직접 처리한다.
    pub(super) fn render(
        &self, selected: bool, cx: &mut Context<Workspace>,
        select: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + Copy + 'static,
    ) -> Div
    {
        let activate = cx.listener(move |view, _: &(), window, cx| select(view, window, cx));
        let tab = control_frame_base(self.id, self.label, self.order).child(self.label).role(Role::Tab).aria_selected(selected)
            .border_b_2().border_color(rgb(0xd5deea)).bg(rgb(0xffffff))
            .px_4().py_2().text_sm().rounded(px(0.))
            .hover(|tab| tab.bg(rgb(0xf0f5fc)))
            .focus(|tab| tab.bg(rgb(0xe7f1ff)))
            .when(selected, |tab| tab.border_color(rgb(0x1464ce)).text_color(rgb(0x1157b3))
                .font_weight(gpui::FontWeight::SEMIBOLD))
            .on_click(cx.listener(move |view, _, window, cx| select(view, window, cx)))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx));
        self.focus.track(tab)
    }
}

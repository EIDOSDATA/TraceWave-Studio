//! @brief 비교 보고서와 정렬의 편집값을 버리기 전에 계속 편집할 선택지를 제공한다.

use super::navigation::trigger;
use crate::workspace::{FocusTarget, Workspace, control};
use gpui::{Context, Div, Role, Window, div, prelude::*};

type Action = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);

pub(super) struct Confirmation
{
    pub(super) visible: bool,
    pub(super) cancel: FocusTarget,
    pub(super) keep: FocusTarget,
    discard: FocusTarget,
}

impl Confirmation
{
    pub(super) fn new(order: isize, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            visible: false,
            cancel: FocusTarget::new(order, window, cx),
            keep: FocusTarget::new(order, window, cx),
            discard: FocusTarget::new(order + 1, window, cx),
        }
    }

    pub(super) fn render(
        &self, [question, keep, discard]: [&'static str; 3], prompt: &'static str,
        actions: [Action; 2], cx: &mut Context<Workspace>,
    ) -> Div
    {
        let edit = trigger(control(keep, "계속 편집", 92), cx, actions[0]);
        let cancel = trigger(control(discard, "입력 버리고 닫기", 93), cx, actions[1]);
        div().child(div().id(question).accessibility_id(question).role(Role::Dialog)
            .aria_label(prompt).p_3().flex().flex_col().gap_2().child(prompt)
            .child(div().flex().flex_wrap().gap_2()
                .child(self.keep.track(edit)).child(self.discard.track(cancel))))
    }
}

//! @brief 같은 급전을 다시 열거나 이탈 확인에서 돌아와도 이전 화면의 조작을 실행하지 않는다.

use super::{Context, Div, ExcitationDraft, Uuid, Window, Workspace};
use crate::workspace::Pane;
use gpui::{AccessibleAction, KeyDownEvent, Stateful, prelude::*};
use std::rc::Rc;

#[derive(Clone, Copy)]
pub(super) enum Action
{
    Polarity(i8),
    Apply,
    Cancel,
}

/// @brief 현재 렌더링한 급전의 여기 편집기만 포인터와 접근성 조작을 받는다.
fn current<'a>(view: &'a Workspace, generation: Uuid, window: &mut Window) -> Option<&'a ExcitationDraft>
{
    if view.pane != Pane::Design || view.has_input_review()
    {
        return None;
    }
    let ports = view.port_view.as_ref()?;
    ports.excitation_draft.as_ref().filter(|draft|
    {
        ports.selected == Some(draft.id) && draft.generation == generation
            && draft.feedback.apply.handle().is_rendered(window)
    })
}

impl ExcitationDraft
{
    /// @brief 편집 명령과 입력을 유지하면서 확인창 이전의 접근성 요소를 만료한다.
    pub(in crate::workspace::port_view) fn renew_controls(&mut self)
    {
        self.generation = Uuid::new_v4();
    }

    /// @brief 선택한 극성에 초점을 남기고 직접 적용과 취소는 기존 급전 경로로 보낸다.
    pub(super) fn bind(&self, button: Stateful<Div>, action: Action, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let generation = self.generation;
        let activate = Rc::new(cx.listener(move |view, _: &(), window, cx|
        {
            if current(view, generation, window).is_none()
            {
                return;
            }
            match action
            {
                Action::Polarity(value) =>
                {
                    if let Some(draft) = view.port_view.as_mut().and_then(|ports| ports.excitation_draft.as_mut())
                    {
                        draft.polarity = Some(value);
                        draft.polarity_focus[draft.polarity_index()].focus(window, cx);
                        cx.notify();
                    }
                }
                Action::Apply => view.apply_port_excitation_draft(window, cx),
                Action::Cancel => view.cancel_port_editor(window, cx),
            }
        }));
        let click = activate.clone();
        button.on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
    }

    /// @brief 조합 상태는 키를 받는 시점에 확인하고 반복 Esc로 초안을 닫지 않는다.
    pub(super) fn bind_escape(&self, panel: Stateful<Div>, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let generation = self.generation;
        panel.on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx|
        {
            if event.keystroke.key != "escape" || event.keystroke.modifiers.modified() || event.is_held
            {
                return;
            }
            if current(view, generation, window).is_some_and(|draft|
                draft.direction.iter().all(|input| input.committed(cx).is_ok()))
            {
                view.cancel_port_editor(window, cx);
                cx.stop_propagation();
            }
        }))
    }
}

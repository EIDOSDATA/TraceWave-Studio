//! @brief 같은 급전을 다시 열거나 이탈 확인에서 돌아와도 이전 화면의 조작을 실행하지 않는다.

use super::{Context, Div, RegionDraft, Uuid, Window, Workspace};
use crate::workspace::Pane;
use gpui::{AccessibleAction, KeyDownEvent, Stateful, prelude::*};
use std::rc::Rc;

/// @brief 현재 선택한 급전의 좌표 편집기에 표시한 명령만 처리한다.
fn current<'a>(view: &'a Workspace, generation: Uuid, window: &mut Window) -> Option<&'a RegionDraft>
{
    if view.pane != Pane::Design || view.has_input_review()
    {
        return None;
    }
    let ports = view.port_view.as_ref()?;
    ports.region_draft.as_ref().filter(|draft|
    {
        ports.selected == Some(draft.id) && draft.generation == generation
            && draft.feedback.apply.handle().is_rendered(window)
    })
}

impl RegionDraft
{
    /// @brief 편집 명령과 입력을 유지하면서 확인창 이전의 접근성 요소를 만료한다.
    pub(in crate::workspace::port_view) fn renew_controls(&mut self)
    {
        self.generation = Uuid::new_v4();
    }

    /// @brief 마우스와 접근성 명령을 같은 확인 및 적용 경로로 연결한다.
    pub(super) fn bind(
        &self, button: Stateful<Div>, action: fn(&mut Workspace, &mut Window, &mut Context<Workspace>),
        cx: &mut Context<Workspace>,
    ) -> Stateful<Div>
    {
        let generation = self.generation;
        let activate = Rc::new(cx.listener(move |view, _: &(), window, cx|
        {
            if current(view, generation, window).is_some()
            {
                action(view, window, cx);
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
                draft.coordinates.iter().all(|quantity| quantity.committed(cx)))
            {
                view.cancel_port_editor(window, cx);
                cx.stop_propagation();
            }
        }))
    }
}

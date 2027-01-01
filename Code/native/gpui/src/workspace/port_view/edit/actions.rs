//! @brief 급전 조건의 적용과 취소를 현재 표시한 포트와 확인 이후의 단추에만 연결한다.

use super::{Context, Div, Draft, Uuid, Window, Workspace};
use crate::workspace::Pane;
use gpui::{AccessibleAction, KeyDownEvent, Stateful, prelude::*};
use std::rc::Rc;

/// @brief 포트가 같아도 이탈 확인이나 오류 교정 이전의 단추는 현재 입력을 바꿀 수 없다.
fn matches_condition(selected: Option<Uuid>, port: Uuid, generation: Uuid, requested: Uuid) -> bool
{
    selected == Some(port) && generation == requested
}

/// @brief 설계 화면에 표시한 작업 대상과 요청이 모두 일치할 때만 입력을 조회한다.
fn current<'a>(view: &'a Workspace, generation: Uuid, window: &mut Window) -> Option<&'a Draft>
{
    if view.pane != Pane::Design || view.has_input_review()
    {
        return None;
    }
    let ports = view.port_view.as_ref()?;
    ports.draft.as_ref().filter(|draft|
    {
        matches_condition(ports.selected, draft.id, draft.generation, generation)
            && draft.feedback.apply.handle().is_rendered(window)
    })
}

impl Draft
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
                draft.reference_plane.committed(cx).is_ok() && draft.quantities.iter().all(|quantity| quantity.committed(cx)))
            {
                view.cancel_port_editor(window, cx);
                cx.stop_propagation();
            }
        }))
    }
}

#[cfg(test)]
mod tests
{
    use super::{Uuid, matches_condition};

    /// @brief 취소 뒤 돌아온 동일 포트와 다른 포트 모두 과거 요청으로 적용하거나 닫을 수 없다.
    #[test]
    fn condition_buttons_belong_to_the_current_port_and_edit_session()
    {
        let port = Uuid::new_v4();
        let current = Uuid::new_v4();
        let previous = Uuid::new_v4();
        assert!(matches_condition(Some(port), port, current, current));
        assert!(!matches_condition(Some(port), port, current, previous));
        assert!(!matches_condition(Some(Uuid::new_v4()), port, current, current));
        assert!(!matches_condition(None, port, current, current));
    }
}

//! @brief 단자 편집의 포인터와 접근성 명령이 현재 화면의 급전과 선택에만 작용하도록 한다.

use super::{Context, Div, KeyDownEvent, PAGE_SIZE, TerminalDraft, Uuid, Window, Workspace};
use crate::workspace::Pane;
use gpui::{AccessibleAction, Stateful, prelude::*};
use std::rc::Rc;

#[derive(Clone, Copy)]
pub(super) enum Action
{
    Open(usize),
    Pick,
    StopPick,
    Page(bool),
    Select(Uuid),
    Reset,
    Apply,
    Cancel,
}

/// @brief 도면에서 직접 고를 때와 달리 목록 명령은 현재 쪽에서만 허용한다.
pub(super) fn visible_choice(choices: &[(Uuid, String)], offset: usize, id: Uuid) -> bool
{
    choices.iter().skip(offset).take(PAGE_SIZE).any(|(candidate, _)| *candidate == id)
}

/// @brief 새 포트는 아직 저장 목록에 없으므로 선택 ID 대신 현재 열린 초안으로 확인한다.
fn current(view: &Workspace, generation: Uuid, window: &mut Window) -> bool
{
    if view.pane != Pane::Design || view.has_input_review()
    {
        return false;
    }
    view.port_view.as_ref().is_some_and(|ports|
    {
        ports.terminal_draft.as_ref().is_some_and(|draft|
        {
            draft.generation == generation && (draft.creating() || ports.selected == Some(draft.port))
                && draft.side_focus[0].handle().is_rendered(window)
        })
    })
}

impl TerminalDraft
{
    /// @brief 적용 명령과 개정은 유지하면서 직전 화면의 버튼만 만료한다.
    pub(in crate::workspace::port_view) fn renew_controls(&mut self)
    {
        self.generation = Uuid::new_v4();
    }

    /// @brief 한 번 실행된 쪽 이동이나 후보 선택을 다른 쪽이나 반대 단자에서 반복하지 않는다.
    pub(super) fn bind(&self, button: Stateful<Div>, action: Action, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let generation = self.generation;
        let activate = Rc::new(cx.listener(move |view, _: &(), window, cx|
        {
            if !current(view, generation, window)
            {
                return;
            }
            let Some(draft) = view.port_view.as_mut().and_then(|ports| ports.terminal_draft.as_mut()) else
            {
                return;
            };
            if let Action::Select(id) = action
                && (draft.active.is_none() || !visible_choice(&draft.choices, draft.offset, id))
            {
                return;
            }
            draft.renew_controls();
            match action
            {
                Action::Open(side) => view.open_port_terminal_choices(side, cx),
                Action::Pick => view.begin_port_terminal_pick(window, cx),
                Action::StopPick =>
                {
                    view.cancel_port_terminal_pick(window, cx);
                }
                Action::Page(forward) => view.page_port_terminal_choices(forward, window, cx),
                Action::Select(id) => view.select_port_terminal(id, window, cx),
                Action::Reset => view.reset_port_terminal_selection(window, cx),
                Action::Apply => view.apply_port_terminal_draft(window, cx),
                Action::Cancel => view.cancel_port_editor(window, cx),
            }
        }));
        let click = activate.clone();
        button.on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
    }

    /// @brief 첫 Esc는 도면 또는 목록 선택만 닫고, 다음 입력에서만 편집을 떠날 수 있다.
    pub(super) fn bind_escape(&self, panel: Div, cx: &mut Context<Workspace>) -> Div
    {
        let generation = self.generation;
        panel.on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx|
        {
            if event.keystroke.key != "escape" || event.keystroke.modifiers.modified() || event.is_held
                || !current(view, generation, window)
            {
                return;
            }
            if let Some(name) = view.port_view.as_ref().and_then(|ports| ports.terminal_draft.as_ref())
                .and_then(|draft| draft.new_name.as_ref())
                && name.committed(cx).is_err()
            {
                return;
            }
            if !view.cancel_port_terminal_pick(window, cx) && !view.close_port_candidates(window, cx)
            {
                view.cancel_port_editor(window, cx);
            }
            cx.stop_propagation();
        }))
    }
}

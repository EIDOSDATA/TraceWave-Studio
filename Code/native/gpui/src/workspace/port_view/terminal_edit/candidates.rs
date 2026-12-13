//! @brief 신호·반환 후보를 쪽별로 표시하고 이름과 다른 단자 초안을 보존한다.

use super::*;

impl TerminalDraft
{
    pub(super) fn choices_panel(&self, side: usize, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let end = (self.offset + PAGE_SIZE).min(self.choices.len());
        let title = TERMINALS[side].1;
        div().id("port-terminal-candidates").accessibility_id("port-terminal-candidates").role(Role::Group)
            .aria_label(format!("{title} 후보")).flex().flex_col().gap_1()
            .child(label("port-terminal-candidates-hint", "Esc로 후보를 닫아도 현재 선택은 유지됩니다.".to_owned()))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("port-terminal-pick-on-board", "도면에서 선택", 94)
                    .on_click(cx.listener(|view, _, window, cx| view.begin_port_terminal_pick(window, cx))))
                .when(self.drawing_pick, |row| row.child(control("port-terminal-pick-cancel", "도면 선택 취소", 95)
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.cancel_port_terminal_pick(window, cx);
                    })))))
            .when(self.drawing_pick, |panel| panel.child(label("port-terminal-pick-hint",
                format!("도면에서 {title}에 연결할 도체를 고르십시오."))))
            .when(self.choices.is_empty(), |panel| panel.child(label("port-terminal-candidates-empty", "선택할 도체가 없습니다.".to_owned())))
            .when(!self.choices.is_empty(), |panel| panel.child(label("port-terminal-candidates-page",
                format!("{}~{end}번 · 총 {}개", self.offset + 1, self.choices.len()))))
            .child(div().flex().flex_wrap().gap_2()
                .when(self.offset > 0, |row| row.child(self.previous.track(control("port-terminal-candidates-previous", "이전 도체", 96)
                    .on_click(cx.listener(|view, _, window, cx| view.page_port_terminal_choices(false, window, cx))))))
                .when(end < self.choices.len(), |row| row.child(self.next.track(control("port-terminal-candidates-next", "다음 도체", 97)
                    .on_click(cx.listener(|view, _, window, cx| view.page_port_terminal_choices(true, window, cx)))))))
            .children(self.choices[self.offset..end].iter().enumerate().map(|(index, (id, name))| {
                let id = *id;
                let chosen = self.terminals[side] == Some(id);
                self.candidates[index].track(named_control(format!("port-terminal-candidate-{id}"), name.clone(), 98 + index as isize)
                    .aria_label(format!("{title} 후보 · {name} · {id}")).aria_selected(chosen)
                    .when(chosen, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, window, cx| view.select_port_terminal(id, window, cx))))
            }))
    }
}

impl Workspace
{
    /// @brief 후보만 닫고 기존 양단 초안과 새 급전 이름은 보존한다.
    pub(super) fn close_port_candidates(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        let Some(view) = &mut self.port_view else
        {
            return false;
        };
        let Some(draft) = &mut view.terminal_draft else
        {
            return false;
        };
        let Some(side) = draft.active.take() else
        {
            return false;
        };
        draft.drawing_pick = false;
        draft.side_focus[side].focus(window, cx);
        view.error = None;
        cx.notify();
        true
    }

    /// @brief 아직 적용하지 않은 두 단자만 초기값으로 되돌리고 첫 변경 위치를 드러낸다.
    pub(super) fn reset_port_terminal_selection(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.port_view else
        {
            return;
        };
        if let Some(draft) = &mut view.terminal_draft
        {
            let first = usize::from(draft.terminals[0] == draft.original[0]);
            draft.terminals = draft.original;
            draft.drawing_pick = false;
            draft.active = None;
            draft.side_focus[first].focus(window, cx);
            view.error = None;
            cx.notify();
        }
    }

    pub(super) fn open_port_terminal_choices(&mut self, side: usize, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.port_view
        {
            if let Some(draft) = &mut view.terminal_draft
            {
                draft.active = Some(side);
                draft.drawing_pick = false;
                let current = draft.choices.iter().position(|(id, _)| Some(*id) == draft.terminals[side]).unwrap_or_default();
                draft.offset = (current / PAGE_SIZE) * PAGE_SIZE;
                view.error = None;
                cx.notify();
            }
        }
    }

    fn page_port_terminal_choices(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.port_view.as_mut().and_then(|view| view.terminal_draft.as_mut())
        {
            let count = draft.choices.len();
            if forward && draft.offset + PAGE_SIZE < count
            {
                draft.offset += PAGE_SIZE;
            }
            if !forward
            {
                draft.offset = draft.offset.saturating_sub(PAGE_SIZE);
            }
            if draft.offset == 0
            {
                draft.next.focus(window, cx);
            }
            else if draft.offset + PAGE_SIZE >= count
            {
                draft.previous.focus(window, cx);
            }
            cx.notify();
        }
    }
}

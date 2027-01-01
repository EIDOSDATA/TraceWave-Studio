//! @brief 급전 이름과 두 단자의 현재 선택을 나란히 검토하고 선택 중단과 편집 취소를 구별한다.

use super::*;

/// @brief 같은 경고를 중복 등록하지 않고 거절된 단자와 함께 보인다.
fn error_label(error: &str) -> gpui::Stateful<Div>
{
    div().id("port-terminal-draft-error").accessibility_id("port-terminal-draft-error")
        .role(Role::Alert).aria_label(error.to_owned()).child(error.to_owned())
}

impl TerminalDraft
{
    /// @brief 후보를 열어도 같은 단자의 표시 이름과 식별자를 유지한다.
    fn side(&self, side: usize, title: &str, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        let id = self.terminals[side];
        let active = self.active == Some(side);
        let button = named_control(format!("port-terminal-draft-choose-{side}"), format!("{title} 선택"), 92 + side as isize)
            .when(active, |button| button.aria_label(format!("{title} 선택 · 후보 열림")).bg(rgb(0xdceaf8)));
        let focus = &self.side_focus[side];
        let row = div().flex().flex_col().p_1().border_1().border_color(rgb(0xd0d8e3))
            .child(label(format!("port-terminal-draft-{side}"), format!("{} {title} · {}", side + 1, self.name(id))))
            .when_some(id, |row, id| row.child(label(format!("port-terminal-draft-id-{side}"), id.to_string()).text_xs()))
            .child(div().flex().child(self.bind(button, Action::Open(side), cx).track_focus(&focus.handle())))
            .when_some(error, |row, message| row.child(error_label(message)));
        // 첫 단자에 진입하면 반환 단자도 아래에서 읽고, 반환 단자에서는 필요한 만큼만 이동한다.
        if side == 0 { focus.track_input_section(row) } else { focus.track_input(row) }
    }

    /// @brief 새 포트 이름과 단자 선택은 같은 초안에 담고 되돌리기로 이름을 지우지 않는다.
    pub(in crate::workspace::port_view) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        let create = self.creating();
        let apply = control("port-terminal-draft-apply", if create { "새 포트 적용" } else { "포트 단자 적용" }, 108);
        let cancel = control("port-terminal-draft-cancel", "취소", 109);
        let rejected = self.rejected.and_then(|index| index.checked_sub(1)).filter(|side| *side < TERMINALS.len());
        let panel = div().w_full().min_w_0().flex().flex_col().gap_1().p_1().border_1().border_color(rgb(0xd0d8e3))
            .child(section_title(if create { "새 집중 포트" } else { "급전 단자 편집" }))
            .child(label("port-terminal-draft-port", if create { format!("새 급전 ID {}", self.port) } else { format!("{} · {}", self.name, self.port) }))
            .when_some(self.new_name.as_ref().zip(self.name_focus.as_ref()), |panel, (name, focus)| panel
                .child(focus.track_input(name.render()))
                .child(label("port-terminal-new-details", "저항, 유효 대역과 급전 영역은 미정으로 시작합니다.".to_owned())))
            .children(TERMINALS.into_iter().enumerate().map(|(side, (_, title))|
            {
                self.side(side, title, error.filter(|_| rejected == Some(side)), cx)
            }))
            .when_some(self.active, |panel, side| panel.child(self.choices_panel(side, cx)))
            .when(self.terminals != self.original, |panel|
            {
                let reset = control("port-terminal-draft-reset", "단자 선택 되돌리기", 107);
                panel.child(label("port-terminal-draft-status", "저장 후 양단 연결을 다시 검사하세요.".to_owned()))
                    .child(div().flex().child(self.bind(reset, Action::Reset, cx)))
            })
            .when_some(error.filter(|_| rejected.is_none()), |panel, error| panel.child(error_label(error)))
            .child(div().flex().flex_wrap().gap_2()
                .child(self.bind(apply, Action::Apply, cx))
                .child(self.bind(cancel, Action::Cancel, cx)));
        // 양쪽 목록의 같은 도체도 현재 단자에서 연 단추로만 선택할 수 있다.
        let panel = self.bind_escape(panel, cx).id(format!("port-terminal-{}", self.generation));
        div().min_w_0().w_full().child(panel)
    }
}

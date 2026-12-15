//! @brief 17~21번 물리 설정의 이동, 입력 보호와 설계 초점 복귀를 공유한다.

use super::{Workspace, control_frame_base};
use gpui::{Context, Div, Role, Stateful, Window, div, prelude::*, rgb};

/// @brief 창의 닫기 확인과 별개로, 다른 설정을 열 때는 현재 입력을 자동으로 버리지 않는다.
pub(super) fn can_leave(unchanged: bool, reviewed: bool, applied: bool,
    error: &mut Option<String>, cx: &mut Context<Workspace>) -> bool
{
    if let Some(message) = pending_message(unchanged, reviewed, applied)
    {
        *error = Some(message.to_owned());
        cx.notify();
        return false;
    }
    true
}

/// @brief 적용 후에는 현재 개정 저장이 먼저이며, 검토·한글 조합 중에는 입력을 유지한다.
fn pending_message(unchanged: bool, reviewed: bool, applied: bool) -> Option<&'static str>
{
    if applied
    {
        return Some("적용한 개정을 저장한 뒤 다른 설정으로 이동하십시오.");
    }
    if reviewed || !unchanged
    {
        return Some("현재 입력을 유지했습니다. 변경을 저장하거나 설계로 돌아가 입력을 취소한 뒤 이동하십시오.");
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page
{
    Stack,
    Surface,
    Scenario,
    Installation,
    Part,
}

const PAGES: [(Page, &str, &str); 5] = [
    (Page::Stack, "physical-stack", "기본 적층"),
    (Page::Surface, "physical-surface", "표면층과 개구"),
    (Page::Scenario, "physical-scenario", "활성 시나리오"),
    (Page::Installation, "physical-installation", "설치 조건"),
    (Page::Part, "physical-part", "외부 물체"),
];

impl Workspace
{
    /// @brief 접근성 호출과 포인터 클릭 모두 실제로 연 탐색 행에 복귀하도록 초점을 유지한다.
    pub(super) fn physical_entry(&self, page: Page, id: &'static str,
        open: fn(&mut Self, &mut Window, &mut Context<Self>), cx: &mut Context<Self>) -> Stateful<Div>
    {
        let index = PAGES.iter().position(|entry| entry.0 == page).expect("물리 설정 페이지");
        let handles = self.physical_focus.as_ref().expect("설계 탐색 초점");
        let origin = handles[index].clone();
        super::control(id, PAGES[index].2, 47 + index as isize)
            .track_focus(&origin)
            .on_click(cx.listener(move |view, _, window, cx|
            {
                origin.focus(window, cx);
                open(view, window, cx);
            }))
    }

    /// @brief 현재 설정 이름과 이동할 수 있는 다른 설정들을 창 너비에 맞춰 표시한다.
    pub(super) fn physical_page(&self, active: Page, content: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div>
    {
        let buttons = PAGES.into_iter().enumerate().map(|(index, (page, id, name))|
        {
            let selected = page == active;
            let title = if selected { format!("{name} · 현재 화면") } else { name.to_owned() };
            let background = if selected { 0x174d78 } else { 0xf8fafc };
            let hover = if selected { 0x174d78 } else { 0xdceaf8 };
            let focus = if selected { 0x69c5ff } else { 0x125ca5 };
            control_frame_base(id, title, 200 + index as isize)
                .border_1().border_color(rgb(0x8298aa)).bg(rgb(background))
                .when(selected, |button| button.text_color(rgb(0xffffff)))
                .hover(move |style| style.bg(rgb(hover)))
                .focus(move |style| style.border_color(rgb(focus)))
                .child(name)
                .on_click(cx.listener(move |view, _, window, cx|
                {
                    view.switch_physical_page(active, page, window, cx);
                }))
        });
        div().id("physical-settings").w_full().flex_1().min_h_0().flex().flex_col().gap_3()
            .child(div().id("physical-navigation").accessibility_id("physical-navigation")
                .role(Role::Group).aria_label("적층과 외부 환경 설정")
                .flex_none().flex().flex_wrap().gap_1().children(buttons))
            .child(content)
    }

    /// @brief 이전 화면의 지연된 입력과 두 번 실행된 전환 명령은 무시한다.
    fn switch_physical_page(&mut self, from: Page, to: Page, window: &mut Window, cx: &mut Context<Self>)
    {
        let confirmation = match from
        {
            Page::Scenario => self.scenario_editor.as_ref().and_then(|editor| editor.confirmation_focus()),
            Page::Installation => self.installation_editor.as_ref().and_then(|editor| editor.confirmation_focus()),
            Page::Part => self.part_editor.as_ref().and_then(|editor| editor.confirmation_focus()),
            _ => None,
        };
        if let Some(stay) = confirmation
        {
            stay.focus(window, cx);
            return;
        }
        if from == to
        {
            return;
        }
        if from == Page::Scenario && to == Page::Installation
            && let Some(id) = self.scenario_editor.as_ref().and_then(|editor| editor.installation_candidate())
        {
            self.open_selected_conditions(id, window, cx);
            return;
        }
        let allowed = match from
        {
            Page::Stack => self.stack_editor.as_mut().is_some_and(|editor| editor.prepare_switch(cx)),
            Page::Surface => self.surface_editor.as_mut().is_some_and(|editor| editor.prepare_switch(cx)),
            Page::Scenario => self.scenario_editor.as_mut().is_some_and(|editor| editor.prepare_switch(cx)),
            Page::Installation => self.installation_editor.as_mut().is_some_and(|editor| editor.prepare_switch(cx)),
            Page::Part => self.part_editor.as_mut().is_some_and(|editor| editor.prepare_switch(cx)),
        };
        if !allowed || self.project.head() != self.project.saved_revision()
        {
            return;
        }
        if from == Page::Installation && to == Page::Scenario
            && self.installation_editor.as_ref().is_some_and(|editor| editor.from_scenario())
        {
            self.return_to_scenario(window, cx);
            return;
        }
        let origin = match from
        {
            Page::Stack => self.stack_editor.take().and_then(|editor| editor.into_origin()),
            Page::Surface => self.surface_editor.take().and_then(|editor| editor.into_origin()),
            Page::Scenario => self.scenario_editor.take().and_then(|editor| editor.into_origin()),
            Page::Installation => self.installation_editor.take().and_then(|editor| editor.into_origin()),
            Page::Part => self.part_editor.take().and_then(|editor| editor.into_origin()),
        };
        if let Some(focus) = origin
        {
            focus.focus(window, cx);
        }
        else
        {
            self.focus_saved_design(window, cx);
        }
        match to
        {
            Page::Stack => self.open_stack_editor(window, cx),
            Page::Surface => self.open_surface_editor(window, cx),
            Page::Scenario => self.open_scenario_editor(window, cx),
            Page::Installation => self.open_installation_editor(window, cx),
            Page::Part => self.open_part_editor(window, cx),
        }
    }
}

#[cfg(test)]
mod tests
{
    use super::{PAGES, pending_message};

    /// @brief 변경이나 검토, 적용이 없는 초기 입력에서만 바로 이동한다.
    #[test]
    fn only_untouched_editors_can_leave()
    {
        for state in 0..8
        {
            let message = pending_message(state & 1 == 0, state & 2 != 0, state & 4 != 0);
            assert_eq!(message.is_none(), state == 0);
        }
        for (index, (page, id, title)) in PAGES.iter().enumerate()
        {
            assert!(PAGES[..index].iter().all(|other| other.0 != *page && other.1 != *id && other.2 != *title));
        }
    }
}

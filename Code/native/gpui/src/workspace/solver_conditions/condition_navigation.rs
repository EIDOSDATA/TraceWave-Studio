//! @brief 해석 조건 탭과 저장 목록의 선택, 페이지 이동 및 미적용 이름 보호를 연결한다.

use super::{PAGE, Section, Workspace, control, label, named_control, rows, section_tab::SectionTab, text, uuid};
use crate::workspace::FocusTarget;
use gpui::{AccessibleAction, Context, Div, FontWeight, Role, Stateful, Window, div, prelude::*, px, rgb};
use serde_json::Value;
use uuid::Uuid;

/// @brief 조건을 넘겨도 동일한 화면 위치에 키보드 초점을 유지한다.
pub(super) struct ConditionNavigation
{
    tabs: [(Section, SectionTab); 3],
    previous: FocusTarget,
    next: FocusTarget,
    choices: [FocusTarget; PAGE],
}

impl ConditionNavigation
{
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            tabs: [
                (Section::Frequency, SectionTab::new("solver-conditions-frequency-tab", "주파수", 28, window, cx)),
                (Section::Grid, SectionTab::new("solver-conditions-grid-tab", "격자와 경계", 29, window, cx)),
                (Section::Output, SectionTab::new("solver-conditions-output-tab", "종료와 기록 출력", 30, window, cx)),
            ],
            previous: FocusTarget::new(32, window, cx),
            next: FocusTarget::new(33, window, cx),
            choices: std::array::from_fn(|index| FocusTarget::new(34 + index as isize, window, cx)),
        }
    }

    /// @brief 탭에 초점만 둔 단계와 실제 선택 명령을 구분한다.
    pub(super) fn tabs(&self, active: Section, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        div().id("solver-conditions-tabs").accessibility_id("solver-conditions-tabs")
            .role(Role::TabList).aria_label("해석 조건 탭").flex().flex_wrap().gap_2()
            .children(self.tabs.iter().map(|(section, tab)|
            {
                let target = *section;
                tab.render(active == target, cx, move |view, window, cx|
                {
                    view.select_condition_section(target, window, cx);
                })
            }))
    }

    /// @brief 긴 조건 이름은 다음 줄로 보내고 현재 선택과 저장 목록의 범위를 함께 표시한다.
    pub(super) fn picker(&self, saved: &[Value], offset: usize, selected: Option<Uuid>, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let end = (offset + PAGE).min(saved.len());
        let mut bar = div().flex().items_center().flex_wrap().gap_2()
            .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("저장 조건"))
            .child(label("solver-conditions-page", format!("{}~{end}번 · 총 {}개", offset + 1, saved.len())));
        if offset > 0
        {
            bar = bar.child(action(&self.previous, control("solver-conditions-previous", "이전 조건", 32), cx,
                |view, window, cx| view.page_solver_conditions(false, window, cx)));
        }
        if end < saved.len()
        {
            bar = bar.child(action(&self.next, control("solver-conditions-next", "다음 조건", 33), cx,
                |view, window, cx| view.page_solver_conditions(true, window, cx)));
        }
        let choices = saved[offset..end].iter().enumerate().filter_map(|(index, condition)|
        {
            let id = uuid(&condition["id"])?;
            let current = Some(id) == selected;
            let button = named_control(format!("solver-condition-{id}"), text(&condition["name"]).to_owned(), 34 + index as isize)
                .aria_selected(current).text_sm().bg(rgb(0xffffff)).border_color(rgb(0xc1cfdf))
                .when(current, |button| button.bg(rgb(0xe7f1ff)).border_color(rgb(0x87b5ed))
                    .text_color(rgb(0x1157b3)).font_weight(FontWeight::SEMIBOLD))
                .focus(|style| style.border_color(rgb(0x123f80)));
            Some(action(&self.choices[index], button, cx, move |view, window, cx|
            {
                view.select_solver_condition(id, index, window, cx);
            }).max_w_full())
        });
        div().id("solver-conditions-picker").accessibility_id("solver-conditions-picker")
            .role(Role::Group).aria_label("저장 조건").flex().flex_col().gap_2().p_2()
            .bg(rgb(0xf4f7fb)).border_1().border_color(rgb(0xd8e2ee)).rounded(px(4.))
            .child(bar).child(div().flex().flex_wrap().gap_2().children(choices))
    }
}

/// @brief 화면 밖의 목록도 좌표 클릭을 거치지 않고 같은 명령 경로에서 선택한다.
pub(super) fn action(
    target: &FocusTarget, control: Stateful<Div>, cx: &mut Context<Workspace>,
    invoke: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + Copy + 'static,
) -> Div
{
    let accessible = cx.listener(move |view, _: &(), window, cx| invoke(view, window, cx));
    target.track(control.on_click(cx.listener(move |view, _, window, cx| invoke(view, window, cx)))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| accessible(&(), window, cx)))
}

impl Workspace
{
    /// @brief 입력 중인 대역 채택 이름은 탭 전환으로 숨기지 않는다.
    fn select_condition_section(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.can_leave_band_adoption(window, cx)
        {
            return;
        }
        if let Some(view) = &mut self.conditions
        {
            if view.section == Section::Frequency && section != Section::Frequency
            {
                view.frequency.leave();
                view.target_comparison.expire();
            }
            view.section = section;
            self.scroll.set_offset(Default::default());
            view.focus.focus(window, cx);
            cx.notify();
        }
    }

    /// @brief 뒤늦게 전달된 이전 페이지의 선택은 무시하고 실제 조건이 바뀔 때만 비교를 지운다.
    fn select_solver_condition(&mut self, id: Uuid, index: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.can_leave_band_adoption(window, cx)
        {
            return;
        }
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let item = rows(&view.report["saved"]).get(view.offset + index);
        if item.and_then(|condition| uuid(&condition["id"])) != Some(id)
        {
            return;
        }
        if view.selected != Some(id)
        {
            view.selected = Some(id);
            view.preview = None;
            view.frequency.reset();
            view.target_comparison.clear();
            view.historical.clear();
        }
        view.navigation.choices[index].focus(window, cx);
        cx.notify();
    }

    /// @brief 마지막 페이지에서 사라지는 단추의 초점을 반대 방향 단추로 옮긴다.
    fn page_solver_conditions(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.can_leave_band_adoption(window, cx)
        {
            return;
        }
        if let Some(view) = &mut self.conditions
        {
            let count = rows(&view.report["saved"]).len();
            if forward && view.offset + PAGE < count
            {
                view.offset += PAGE;
            }
            else if !forward
            {
                view.offset = view.offset.saturating_sub(PAGE);
            }
            if view.offset == 0 || (forward && view.offset + PAGE < count)
            {
                view.navigation.next.focus(window, cx);
            }
            else
            {
                view.navigation.previous.focus(window, cx);
            }
            cx.notify();
        }
    }
}

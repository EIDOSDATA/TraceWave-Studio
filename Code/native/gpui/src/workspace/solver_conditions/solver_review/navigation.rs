//! @brief 실행 전 검토의 입력 검사, 메시 탭과 관련 편집기로 이동한다.

use super::{InputReview, ReviewPage, Workspace, control};
use crate::workspace::Pane;
use gpui::{Context, Div, Role, Window, div, prelude::*};

impl InputReview
{
    /// @brief 두 탭에서 같은 검사 자료를 사용하고 탭 선택만으로 검사를 실행하지 않는다.
    pub(super) fn tabs(&self, cx: &mut Context<Workspace>) -> Div
    {
        let tabs = div().id("solver-review-tabs").accessibility_id("solver-review-tabs")
            .role(Role::TabList).aria_label("해석 실행 전 검토 탭").flex().flex_wrap().gap_2()
            .child(self.input_tab.render(self.page == ReviewPage::Input, cx, |view, window, cx|
            {
                select_page(view, ReviewPage::Input, window, cx);
            }))
            .child(self.mesh_tab.render(self.page == ReviewPage::Mesh, cx, |view, window, cx|
            {
                select_page(view, ReviewPage::Mesh, window, cx);
            }));
        div().child(tabs)
    }

    /// @brief 긴 입력 표나 자원 표를 지난 뒤에도 상단 명령의 실제 위치로 돌아간다.
    pub(super) fn actions(&self, can_check: bool, show_ports: bool, cx: &mut Context<Workspace>) -> Div
    {
        let mut bar = div().flex().flex_wrap().gap_2();
        if can_check
        {
            let check = crate::workspace::control_frame_base("solver-input-check", "현재 입력 검사", 31)
                .child("현재 입력 검사").border_1()
                .bg(gpui::rgb(0x1464ce)).border_color(gpui::rgb(0x1464ce)).text_color(gpui::rgb(0xffffff))
                .hover(|button| button.bg(gpui::rgb(0x1157b3)))
                .focus(|button| button.bg(gpui::rgb(0xdceaf8)).text_color(gpui::rgb(0x0b2545))
                    .border_color(gpui::rgb(0x102f52)).underline())
                .on_click(cx.listener(|view, _, _, cx| view.start_solver_mesh_preview(cx)));
            bar = bar.child(self.check.track(check));
        }
        let conditions = control("solver-input-conditions", "해석 조건 입력", 32)
            .on_click(cx.listener(|view, _, window, cx| view.open_solver_conditions(window, cx)));
        bar = bar.child(self.conditions.track(conditions));
        if show_ports
        {
            let ports = control("solver-input-ports", "급전 정의 열기", 33)
                .on_click(cx.listener(|view, _, window, cx|
                {
                    view.pane = Pane::Design;
                    view.open_saved_ports(window, cx);
                }));
            bar = bar.child(self.ports.track(ports));
        }
        if can_check
        {
            let study = control("solver-input-study", "새 격자 연구", 39)
                .on_click(cx.listener(|view, _, window, cx| view.open_grid_study(window, cx)));
            bar = bar.child(self.study.track(study));
        }
        let progress = control("solver-input-study-progress", "연구 진행", 40)
            .on_click(cx.listener(|view, _, window, cx| view.open_study_progress(None, window, cx)));
        bar.child(self.progress.track(progress))
    }
}

/// @brief 선택한 탭의 제목부터 다시 읽고 기존 조건과 검사 결과는 유지한다.
fn select_page(view: &mut Workspace, page: ReviewPage, window: &mut Window, cx: &mut Context<Workspace>)
{
    if let Some(conditions) = &mut view.conditions
    {
        conditions.review.page = page;
        view.scroll.set_offset(Default::default());
        conditions.review.focus(window, cx);
        cx.notify();
    }
}

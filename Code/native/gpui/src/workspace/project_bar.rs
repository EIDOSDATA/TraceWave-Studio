//! @brief 프로젝트 이름과 작업 전환을 본문의 스크롤 바깥에 유지한다.

use super::{Pane, Workspace, control_frame_base, label};
use gpui::{Context, Div, Role, Stateful, div, prelude::*, px, rgb};

/// @brief 현재 작업은 색과 접근성 이름으로 구분하고 모든 작업은 같은 이동 경로를 거친다.
fn destination(id: &'static str, title: &'static str, order: isize, current: bool) -> Stateful<Div>
{
    let name = if current
    {
        format!("{title} · 선택됨")
    }
    else
    {
        title.to_owned()
    };
    control_frame_base(id, name, order).text_sm().px_3().py_1().rounded(px(3.))
        .border_1().border_color(gpui::rgba(0)).child(title)
        .when(current, |tab| tab.bg(rgb(0x1464ce)).text_color(rgb(0xffffff)))
        .when(!current, |tab| tab.hover(|style| style.bg(rgb(0xe7effb))))
        .focus(|style| style.border_color(rgb(0x102f52)))
}

impl Workspace
{
    /// @brief 넓은 창과 좁은 창에서 같은 명령과 초점 순서를 유지한다.
    pub(super) fn project_bar(&self, cx: &mut Context<Self>) -> Div
    {
        let entries = [
            ("show-design", "설계", 16, Pane::Design, self.design_tab_focus.as_ref()),
            ("show-results", "결과", 17, Pane::Results, self.results_tab_focus.as_ref()),
            ("show-output", "출력", 21, Pane::Output, self.output_tab_focus.as_ref()),
            ("show-jobs", "작업", 22, Pane::Jobs, None),
            ("show-cad", "3D 형상", 23, Pane::Cad, self.cad_tab_focus.as_ref()),
            ("show-target-band", "목표", 25, Pane::TargetBand, None),
            ("show-solver-conditions", "해석 조건", 26, Pane::Conditions, None),
            ("show-solver-review", "실행 전 검토", 27, Pane::SolverReview, None),
        ];
        let tabs = div().id("workspace-destinations").accessibility_id("workspace-destinations")
            .role(Role::Group).aria_label("작업 전환").flex().flex_wrap().gap_1()
            .children(entries.into_iter().map(|(id, title, order, pane, focus)|
            {
                destination(id, title, order, self.pane == pane)
                    .when_some(focus, |tab, handle| tab.track_focus(handle))
                    .on_click(cx.listener(move |view, _, window, cx| view.request_navigation(pane, window, cx)))
            }));
        let saved = self.project.saved_revision();
        let dirty = self.project.head() != saved;
        let project = div().flex_1().min_w_0().flex().items_center().gap_2()
            .child(div().id("project-name").accessibility_id("project-name").role(Role::Heading)
                .aria_level(1).aria_label(self.title.clone()).min_w_0().truncate()
                .text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(self.title.clone()))
            .child(div().id("saved-revision").accessibility_id("saved-revision").role(Role::Label)
                .aria_value(format!("저장 개정 {saved}")).flex_none().text_xs().text_color(rgb(0x51637b))
                .child(format!("저장 개정 {:.8}", saved.to_string())))
            .when(dirty, |row| row.child(label("design-unsaved", "미저장 변경 있음".to_owned())
                .flex_none().text_xs().text_color(rgb(0x92400e))));
        div().w_full().flex_none().flex().items_center().gap_3().px_3().py_1()
            .bg(rgb(0xffffff)).border_b_1().border_color(rgb(0xd5deea))
            .child(project).child(tabs)
    }

    /// @brief 본문을 스크롤해도 프로젝트 명령과 작업 상태는 같은 위치에 둔다.
    pub(super) fn studio_shell(&self, contents: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div>
    {
        div().id("studio-shell").w_full().min_h_0().flex_1().flex().flex_col()
            .text_color(rgb(0x20344c)).bg(rgb(0xf1f4f8))
            .child(self.project_bar(cx))
            .child(self.with_job_dock(contents, cx))
    }
}

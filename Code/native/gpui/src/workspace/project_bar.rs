//! @brief 프로젝트 이름과 작업 전환을 본문의 스크롤 바깥에 유지한다.

use super::{Pane, Workspace, control_frame_base, label};
use gpui::{AccessibleAction, Context, Div, Role, Stateful, Window, div, prelude::*, px, rems, rgb};

impl Pane
{
    /// @brief 작업 전환 단추와 이탈 확인이 같은 목적지를 가리키게 한다.
    pub(super) fn title(self) -> &'static str
    {
        match self
        {
            Self::Design => "설계",
            Self::Results => "결과",
            Self::Output => "출력",
            Self::Jobs => "작업",
            Self::Problems => "문제",
            Self::Cad => "3D 형상",
            Self::TargetBand => "목표",
            Self::Conditions => "해석 조건",
            Self::SolverReview => "실행 전 검토",
            Self::GridStudy => "격자 연구",
            Self::StudyProgress => "연구 진행",
        }
    }
}

/// @brief 현재 작업은 밑줄과 접근성 이름으로 표시하고, 초점은 별도 테두리로 구분한다.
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
        .when(current, |tab| tab.relative().bg(rgb(0x1464ce)).text_color(rgb(0xffffff))
            .child(div().absolute().left(px(6.)).right(px(6.)).bottom(px(2.)).h(px(2.)).bg(rgb(0xffffff))))
        .when(!current, |tab| tab.hover(|style| style.bg(rgb(0xe7effb))))
        .focus(|style| style.border_color(rgb(0x051329)))
}

/// @brief 화면에는 저장 개정의 앞 여덟 자리를, 접근성 값에는 전체 식별자를 제공한다.
pub(crate) fn saved_caption(saved: uuid::Uuid) -> (String, String)
{
    (format!("저장 개정 {:.8}", saved.to_string()), format!("저장 개정 {saved}"))
}

impl Workspace
{
    /// @brief 작업대와 입력 확인창에서 같은 저장 개정과 미저장 상태를 읽기 전용으로 표시한다.
    pub(super) fn project_identity(&self, name_id: &'static str, saved_id: &'static str, dirty_id: &'static str) -> Div
    {
        let saved = self.project.saved_revision();
        let (caption, full) = saved_caption(saved);
        div().min_w_0().flex().items_center().gap_x_2().gap_y_1()
            .child(div().id(name_id).accessibility_id(name_id).role(Role::Heading)
                .aria_level(1).aria_label(self.title.clone()).min_w_0().truncate()
                .text_sm().font_weight(gpui::FontWeight::SEMIBOLD).child(self.title.clone()))
            .child(div().id(saved_id).accessibility_id(saved_id).role(Role::Label)
                .aria_value(full).flex_none().text_xs().text_color(rgb(0x51637b)).child(caption))
            .when(self.project.head() != saved, |row| row.child(label(dirty_id, "미저장 변경 있음".to_owned())
                .flex_none().text_xs().text_color(rgb(0x92400e))))
    }

    /// @brief 화면 밖의 좌표를 누르지 않고 작업 종류에 맞는 기존 저장 절차를 호출한다.
    fn save_from_bar(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.pane == Pane::Design || self.project.head() == self.project.saved_revision()
        {
            return;
        }
        if matches!(self.pane, Pane::Conditions | Pane::SolverReview)
        {
            self.save_solver_conditions(window, cx);
        }
        else
        {
            self.save_pending_revision(window, cx);
        }
    }

    /// @brief 긴 비교 보고서를 읽은 뒤에도 저장 단추와 키보드 초점을 같은 위치에 유지한다.
    fn save_button(&self, cx: &mut Context<Self>) -> Stateful<Div>
    {
        let activate = cx.listener(|view, _: &(), window, cx| view.save_from_bar(window, cx));
        control_frame_base("save-results-revision", "미저장 개정 저장", 19)
            .when_some(self.save_revision_focus.as_ref(), |button, focus| button.track_focus(focus))
            .px_3().py_1().text_sm().rounded(px(3.)).bg(rgb(0x1464ce)).text_color(rgb(0xffffff))
            .border_1().border_color(gpui::rgba(0))
            .focus(|button| button.border_color(rgb(0x0a2549)))
            .hover(|button| button.bg(rgb(0x104e9f)))
            .child("개정 저장")
            .on_click(cx.listener(|view, _, window, cx| view.save_from_bar(window, cx)))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
    }

    /// @brief 넓은 창과 좁은 창에서 같은 명령과 초점 순서를 유지한다.
    pub(super) fn project_bar(&self, cx: &mut Context<Self>) -> Div
    {
        let entries = [
            ("show-design", 16, Pane::Design, self.design_tab_focus.as_ref()),
            ("show-results", 17, Pane::Results, self.results_tab_focus.as_ref()),
            ("show-output", 21, Pane::Output, self.output_tab_focus.as_ref()),
            ("show-jobs", 22, Pane::Jobs, None),
            ("show-cad", 23, Pane::Cad, self.cad_tab_focus.as_ref()),
            ("show-target-band", 25, Pane::TargetBand, None),
            ("show-solver-conditions", 26, Pane::Conditions, None),
            ("show-solver-review", 27, Pane::SolverReview, None),
        ];
        let tabs = div().id("workspace-destinations").accessibility_id("workspace-destinations")
            .role(Role::Group).aria_label("작업 전환").min_w_0().flex().flex_wrap().gap_1()
            .children(entries.into_iter().map(|(id, order, pane, focus)|
            {
                destination(id, pane.title(), order, self.pane == pane)
                    .when_some(focus, |tab, handle| tab.track_focus(handle))
                    .on_click(cx.listener(move |view, _, window, cx| view.request_navigation(pane, window, cx)))
            }));
        let dirty = self.project.head() != self.project.saved_revision();
        // @brief 개정 표시가 전환 단추를 덮기 전에 단추 묶음을 다음 줄로 보낸다.
        let project = self.project_identity("project-name", "saved-revision", "design-unsaved")
            .flex_1().flex_basis(rems(if dirty { 20. } else { 13. })).flex_wrap();
        div().w_full().flex_none().flex().flex_wrap().items_center().gap_x_3().gap_y_1().px_3().py_1()
            .bg(rgb(0xffffff)).border_b_1().border_color(rgb(0xd5deea))
            .child(project)
            .when(dirty && self.pane != Pane::Design, |bar| bar.child(self.save_button(cx)))
            .child(tabs)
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

#[cfg(test)]
mod tests
{
    use super::saved_caption;
    use uuid::Uuid;

    /// @brief 두 개정의 앞 여덟 자리가 같아도 보조 기술에는 서로 다른 저장 개정을 제공한다.
    #[test]
    fn keeps_complete_saved_identity_for_matching_short_ids()
    {
        let first = Uuid::from_u128(0x2c56fbdb_f28b_44cc_be45_8a6ef8090300);
        let second = Uuid::from_u128(0x2c56fbdb_f28b_44cc_be45_8a6ef8090301);
        let (short, full) = saved_caption(first);
        let (other_short, other_full) = saved_caption(second);
        assert_eq!(short, "저장 개정 2c56fbdb");
        assert_eq!(short, other_short);
        assert_eq!(full, format!("저장 개정 {first}"));
        assert_eq!(other_full, format!("저장 개정 {second}"));
    }
}

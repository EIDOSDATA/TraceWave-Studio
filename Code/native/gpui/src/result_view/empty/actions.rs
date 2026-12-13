//! @brief 결과 없는 작업면에서 파일 검토와 해석 입력, 작업 및 실제 원본으로 이동한다.

use super::{DesktopSolverAttempt, EmptyView, Publication, Tab, Workspace, attempt};
use crate::result_view::workbench::command;
use crate::workspace::{control, control_frame_base};
use gpui::{AccessibleAction, Context, Div, Stateful, Window, div, prelude::*, rgb};
use std::rc::Rc;

/// @brief 키보드와 Windows 접근성 실행에서도 같은 프로젝트 내의 전환만 수행한다.
fn navigate(
    button: Stateful<Div>, cx: &mut Context<Workspace>,
    action: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) -> Stateful<Div>
{
    let activate = Rc::new(cx.listener(move |view, _: &(), window, cx|
    {
        action(view, window, cx);
    }));
    let click = activate.clone();
    button.on_click(move |_, window, cx| click(&(), window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
}

/// @brief 실행 전 검토와 완료 원본 열기를 같은 강조 색으로 구분한다.
fn primary(id: &'static str, title: &'static str, order: isize) -> Stateful<Div>
{
    control_frame_base(id, title, order).child(title).px_3().border_1()
        .bg(rgb(0x1464ce)).border_color(rgb(0x1464ce)).text_color(rgb(0xffffff))
        .hover(|button| button.bg(rgb(0x1157b3)))
        .focus(|button| button.border_color(rgb(0x102f52)))
}

impl EmptyView
{
    /// @brief 결과가 등록되어도 보고 있던 작업 단추를 제거하거나 새 원본으로 강제 이동하지 않는다.
    pub(super) fn actions(
        &self, job: Option<&DesktopSolverAttempt>, publication: Option<Publication>,
        selectable: bool, can_select: bool, cx: &mut Context<Workspace>,
    ) -> Div
    {
        let open = navigate(control("result-empty-open", "기존 결과 열기", 35), cx, |workspace, window, cx|
        {
            let resume = workspace.update_results(|view, _| view.measurement.has_import_draft());
            if resume == Some(true)
            {
                crate::result_view::measurement::editor::resume_import(workspace, window, cx);
                return;
            }
            if let Some(handle) = workspace.update_results(|view, _|
            {
                view.tab = Tab::Import;
                view.import.source_focus()
            })
            {
                handle.focus(window, cx);
                cx.notify();
            }
        });
        let review = if publication.is_some() && can_select
        {
            control("result-empty-review", "해석 입력 확인", 36)
        }
        else
        {
            primary("result-empty-review", "해석 입력 확인", 36)
        };
        let review = navigate(review, cx, |workspace, window, cx| workspace.open_solver_review(window, cx));
        let mut actions = div().w_full().flex().flex_wrap().justify_center().gap_2()
            .child(self.open.track(open)).child(self.review.track(review));
        if let Some(job) = job
        {
            let id = job.job;
            let open_job = navigate(control("result-empty-job", "해석 작업 보기", 37), cx, move |workspace, window, cx|
            {
                workspace.open_solver_job(id, window, cx);
            });
            actions = actions.child(self.job.track(open_job));
        }
        if let Some(record) = publication.filter(|_| can_select)
        {
            let open = primary("result-empty-published", "완료 해석 결과 열기", 38);
            actions = actions.child(self.published.track(command(open, cx, move |view, project|
            {
                if view.empty.publication != Some(record) || view.has_edit_draft() || !view.detail.is_null()
                    || !attempt(project, view.scope).is_some_and(|job| record.matches(&job))
                {
                    return None;
                }
                view.tab = Tab::Network;
                view.select(project, record.source());
                view.chart_handle().or_else(|| Some(view.source_focus()))
            })));
        }
        if selectable
        {
            let choose = control("result-empty-choose", "원본 목록으로 이동", 39);
            actions = actions.child(self.choose.track(command(choose, cx, |view, _| Some(view.source_focus()))));
        }
        actions
    }
}

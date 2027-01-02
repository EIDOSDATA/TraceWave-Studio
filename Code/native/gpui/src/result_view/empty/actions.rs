//! @brief 결과 없는 작업면에서 파일 검토와 해석 입력, 작업 및 실제 원본으로 이동한다.

use super::{DesktopSolverAttempt, EmptyView, Publication, Tab, Workspace, attempt};
use super::controls::Controls;
use crate::preferences::{self, CommandFocus};
use crate::workspace::{control, control_frame_base};
use gpui::{Context, Div, Stateful, Window, div, prelude::*, rgb};

/// @brief 작성 중인 측정 기록이 있으면 입력한 값을 유지한 채 가져오기로 돌아간다.
fn open_import(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    if workspace.update_results(|view, _| view.measurement.has_import_draft()) == Some(true)
    {
        crate::result_view::measurement::editor::resume_import(workspace, window, cx);
        return;
    }
    if let Some(handle) = workspace.update_results(|view, _|
    {
        view.empty.renew_controls();
        view.tab = Tab::Import;
        view.import.source_focus()
    })
    {
        handle.focus(window, cx);
        cx.notify();
    }
}

/// @brief 현재 목록에서 확인한 실행만 선택하고 선택에 실패하면 원본 목록으로 돌아간다.
fn open_result(record: Publication, workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>)
{
    let focus = workspace.update_results(|view, project|
    {
        if view.empty.publication != Some(record) || view.has_edit_draft()
            || !attempt(project, view.scope).is_some_and(|job| record.matches(&job))
        {
            return None;
        }
        view.tab = Tab::Network;
        view.select(project, record.source());
        view.chart_handle().or_else(|| Some(view.source_focus()))
    });
    if let Some(handle) = focus.flatten()
    {
        handle.focus(window, cx);
        cx.notify();
    }
}

/// @brief 실행 전 검토와 완료 원본 열기를 같은 강조 색으로 구분한다.
fn primary(id: &'static str, title: &'static str, order: isize, focus: CommandFocus) -> Stateful<Div>
{
    control_frame_base(id, title, order).child(title).px_3().border_1()
        .bg(rgb(0x1464ce)).border_color(rgb(0x1464ce)).text_color(rgb(0xffffff))
        .hover(|button| button.bg(rgb(0x1157b3)))
        .focus(|button| focus.apply(button))
}

impl EmptyView
{
    /// @brief 결과가 등록되어도 보고 있던 작업 단추를 제거하거나 새 원본으로 강제 이동하지 않는다.
    pub(super) fn actions(
        &self, job: Option<&DesktopSolverAttempt>, publication: Option<Publication>,
        selectable: bool, can_select: bool, cx: &mut Context<Workspace>,
    ) -> Stateful<Div>
    {
        let controls = Controls::new(self.generation, job);
        let focus = CommandFocus::new(preferences::system_colors(preferences::current(cx)));
        let open = control("result-empty-open", "파일 가져오기", 35);
        let review = if publication.is_some() && can_select
        {
            control("result-empty-review", "해석 입력 확인", 36)
        }
        else
        {
            primary("result-empty-review", "해석 입력 확인", 36, focus)
        };
        div().id(controls.id()).w_full().flex().flex_wrap().justify_center().gap_1()
            .child(controls.bind(&self.open, open, cx, open_import))
            .child(controls.bind(&self.review, review, cx, Workspace::open_solver_review))
            .when_some(job, |row, job|
            {
                let id = job.job;
                let show = control("result-empty-job", "작업 보기", 37);
                row.child(controls.bind(&self.job, show, cx, move |workspace, window, cx|
                {
                    workspace.open_solver_job(id, window, cx);
                }))
            })
            .when_some(publication.filter(|_| can_select), |row, record|
            {
                let show = primary("result-empty-published", "완료 결과 열기", 38, focus);
                row.child(controls.bind(&self.published, show, cx, move |workspace, window, cx|
                {
                    open_result(record, workspace, window, cx);
                }))
            })
            .when(selectable, |row|
            {
                let choose = control("result-empty-choose", "원본 목록", 39).aria_label("원본 목록으로 이동");
                row.child(controls.bind(&self.choose, choose, cx, |workspace, window, cx|
                {
                    if let Some(handle) = workspace.update_results(|view, _| view.source_focus())
                    {
                        handle.focus(window, cx);
                        cx.notify();
                    }
                }))
            })
    }
}

//! @brief 설계·결과·출력 아래에서 최근 작업과 로그를 조회하고 상세를 펼친다.

use gpui::{Context, Div, Role, Stateful, Window, div, prelude::*, relative, rgb};
use uuid::Uuid;

use super::{Pane, Workspace, control, event_details, identity, label, named_control_frame, row_action, state, text};
use crate::workspace::TargetDeparture;

const PREVIEW_COUNT: usize = 2;
const JOB_COLUMNS: [f32; 4] = [0.28, 0.24, 0.16, 0.27];
const EVENT_COLUMNS: [f32; 3] = [0.26, 0.22, 0.48];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::workspace) enum JobDock
{
    #[default]
    Jobs,
    Events,
    Problems,
}

impl Workspace
{
    /// @brief 작업·로그 요약을 작업 화면 스크롤의 바깥 아래에 고정한다.
    pub(in crate::workspace) fn with_job_dock(&self, contents: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div>
    {
        let expanded = match self.job_dock
        {
            JobDock::Problems => self.pane == Pane::Problems,
            JobDock::Jobs => self.pane == Pane::Jobs && self.jobs.as_ref().is_some_and(|view|
                view.events.is_none() && view.log.is_none()),
            JobDock::Events => self.pane == Pane::Jobs && self.jobs.as_ref().is_some_and(|view| view.events.is_some()),
        };
        let tabs = div().flex().flex_wrap().gap_2()
            .children([(JobDock::Problems, "job-dock-problems", "문제"),
                (JobDock::Jobs, "job-dock-jobs", "작업"), (JobDock::Events, "job-dock-events", "로그")]
                .into_iter().enumerate().map(|(index, (tab, id, title))| {
                    control(id, title, 2200 + index as isize).aria_selected(tab == self.job_dock)
                        .when(tab == self.job_dock, |button| button.bg(rgb(0xdceaf8)))
                        .on_click(cx.listener(move |workspace, _, _, cx| {
                            workspace.job_dock = tab;
                            cx.notify();
                        }))
                }))
            .when(!expanded, |tabs| tabs.child(control("job-dock-expand", match self.job_dock
            {
                JobDock::Jobs => "작업 펼쳐 보기",
                JobDock::Events => "로그 펼쳐 보기",
                JobDock::Problems => "문제 펼쳐 보기",
            }, 2205).on_click(cx.listener(|workspace, _, window, cx| {
                let dock = workspace.job_dock;
                if !workspace.request_target_departure(TargetDeparture::ExpandDock(dock),window,cx)
                {
                    workspace.expand_job_dock(dock,window,cx);
                }
            }))));
        let preview = match self.job_dock
        {
            JobDock::Jobs => self.dock_jobs(cx),
            JobDock::Events => self.dock_events(),
            JobDock::Problems => self.problems.as_ref().map_or_else(
                || div().child(label("job-dock-problem-empty", "검사한 입력이 없습니다.".to_owned())),
                |problems| problems.render_preview(&self.project)),
        };
        div().id("project-with-job-dock").w_full().flex().flex_col().flex_1().min_h_0().gap_2().child(contents)
            .child(div().id("job-dock").accessibility_id("job-dock").role(Role::Group)
                .aria_label("하단 작업과 로그").flex_none().w_full().flex().flex_col().gap_1().p_2()
                .border_1().border_color(rgb(0xd0d8e3)).bg(rgb(0xf1f5f9)).child(tabs).child(preview))
    }

    fn dock_jobs(&self, cx: &mut Context<Self>) -> Div
    {
        let jobs = self.project.desktop_job_preview(PREVIEW_COUNT);
        if jobs.is_empty()
        {
            return div().child(label("job-dock-empty", "기록된 작업이 없습니다.".to_owned()));
        }
        div().w_full().flex().flex_col().gap_1()
            .child(columns(["작업", "입력 개정", "상태", "다음 동작"], JOB_COLUMNS).px_2().bg(rgb(0xe8eff7)))
            .children(jobs.iter().enumerate().filter_map(|(index, row)| {
                let id = identity(&row["id"])?;
                let task = text(&row["title"]);
                let revision = text(&row["revision"]);
                let status = state(&row["state"]);
                let action = row_action(row);
                let title = format!("{task} · 입력 개정 {revision} · 상태 {status} · {action}");
                Some(named_control_frame(format!("job-dock-row-{id}"), title, 2203 + index as isize)
                    .child(columns([task, revision.split('-').next().unwrap_or(revision), status, action], JOB_COLUMNS))
                    .on_click(cx.listener(move |workspace, _, window, cx| {
                        if !workspace.request_target_departure(TargetDeparture::SelectDockJob(id),window,cx)
                        {
                            workspace.expand_dock_job(id,window,cx);
                        }
                    })))
            }))
    }

    fn dock_events(&self) -> Div
    {
        let events = self.project.desktop_event_preview(PREVIEW_COUNT);
        if events.is_empty()
        {
            return div().child(label("job-dock-log-empty", "기록된 작업 이벤트가 없습니다.".to_owned()));
        }
        div().w_full().flex().flex_col().gap_1()
            .child(columns(["UTC 시각", "범위", "메시지"], EVENT_COLUMNS).px_2().bg(rgb(0xe8eff7)))
            .children(events.iter().map(|row| {
                let time = text(&row["utc"]);
                let scope = text(&row["scope"]);
                let message = format!("{}{}", state(&row["state"]), event_details(row));
                let name = format!("{time} · {scope} · {message}");
                div().id(format!("job-dock-event-{}-{}", text(&row["job_id"]), row["seq"]))
                    .role(Role::Group).aria_label(name).px_2().py_1()
                    .child(columns([time, scope, message.as_str()], EVENT_COLUMNS))
            }))
    }

    /// @brief 하단 요약에서 선택한 목록을 기존 전체 화면으로 연다.
    pub(in crate::workspace) fn expand_job_dock(&mut self, dock: JobDock, window: &mut Window, cx: &mut Context<Self>)
    {
        match dock
        {
            JobDock::Problems => self.open_problems(window,cx),
            JobDock::Jobs => self.open_jobs(window,cx),
            JobDock::Events =>
            {
                self.open_jobs(window,cx);
                self.open_job_events(window,cx);
            }
        }
    }

    /// @brief 요약에서 누른 실제 작업을 전체 목록에서 바로 선택한다.
    pub(in crate::workspace) fn expand_dock_job(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        self.open_jobs(window, cx);
        if let Some(view) = self.jobs.as_mut()
        {
            view.filter = super::Filter::All;
            view.offset = 0;
            view.selected = Some(id);
            view.cancel_notice = None;
            view.queried = None;
            cx.notify();
        }
    }
}

/// @brief 좁은 창에서도 머리글과 요약 행의 열 순서를 유지한다.
fn columns<const COUNT: usize>(cells: [&str; COUNT], widths: [f32; COUNT]) -> Div
{
    div().w_full().flex().items_start().gap_1().text_sm()
        .children(cells.into_iter().zip(widths).map(|(text, width)|
            div().w(relative(width)).min_w_0().child(text.to_owned())))
}

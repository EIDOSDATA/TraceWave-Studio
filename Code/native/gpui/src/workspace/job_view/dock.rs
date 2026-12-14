//! @brief 설계·결과·출력 아래에서 최근 작업과 로그를 조회하고 상세를 펼친다.

mod activation;
mod status;

use gpui::{Context, Div, FontWeight, Role, Stateful, Window, div, prelude::*, px, relative, rgb};
use uuid::Uuid;

use super::{Pane, Workspace, event_details, identity, label, row_action, state, text};
use crate::workspace::control_frame_base;
use activation::Origin;

const PREVIEW_COUNT: usize = 2;
const JOB_COLUMNS: [f32; 4] = [0.28, 0.24, 0.16, 0.27];
const EVENT_COLUMNS: [f32; 3] = [0.25, 0.31, 0.40];
const PAPER: u32 = 0xffffff;
const DIVIDER: u32 = 0xd5deea;
const INK: u32 = 0x20344c;
const ACCENT: u32 = 0x1464ce;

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
    /// @brief 탭에서 벗어났다가 돌아오더라도 이전 도크의 확장과 행 열기 명령을 재사용하지 않는다.
    pub(in crate::workspace) fn select_job_dock(&mut self, tab: JobDock)
    {
        if self.job_dock != tab
        {
            self.job_dock = tab;
            self.job_dock_generation = Uuid::new_v4();
        }
    }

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
        let layout = crate::preferences::layout(cx);
        let hidden = match self.pane
        {
            Pane::Design => layout.design_summary_hidden,
            Pane::Results => layout.hide_results_summary(),
            _ => false,
        };
        let preview = (!hidden).then(||
        {
            let content = match self.job_dock
            {
                JobDock::Jobs => self.dock_jobs(cx),
                JobDock::Events => self.dock_events(),
                JobDock::Problems => self.problems.as_ref().map_or_else(
                    || empty_notice("job-dock-problem-empty", "검사한 입력이 없습니다."),
                    |problems| problems.render_preview(&self.project).px(px(10.)).py(px(3.))),
            };
            div().id("job-dock-preview").accessibility_id("job-dock-preview")
                .role(Role::Group).aria_label("하단 요약").w_full().child(content)
        });
        div().id("project-with-job-dock").w_full().flex().flex_col().flex_1().min_h_0().gap(px(4.)).child(contents)
            .child(div().id("job-dock").accessibility_id("job-dock").role(Role::Group)
                .aria_label("하단 작업과 로그").flex_none().w_full().flex().flex_col()
                .border_1().border_color(rgb(DIVIDER)).bg(rgb(PAPER))
                .text_size(px(13.)).line_height(px(18.)).text_color(rgb(INK))
                .child(self.dock_tabs(expanded, hidden, cx)).children(preview))
    }

    /// @brief 선택한 요약은 밑줄로, 키보드 초점은 배경색으로 구분한다.
    fn dock_tabs(&self, expanded: bool, hidden: bool, cx: &mut Context<Self>) -> Div
    {
        let choices = [
            (JobDock::Problems, "job-dock-problems", "문제"),
            (JobDock::Jobs, "job-dock-jobs", "작업"),
            (JobDock::Events, "job-dock-events", "로그"),
        ];
        let tabs = div().flex().flex_wrap().children(choices.into_iter().enumerate().map(|(index, (tab, id, title))|
        {
            let selected = tab == self.job_dock;
            dock_button(id, title, 2200 + index as isize).aria_selected(selected)
                .px(px(15.)).border_b_2().border_color(rgb(PAPER))
                .when(selected, |button| button.border_color(rgb(ACCENT)).text_color(rgb(ACCENT))
                    .font_weight(FontWeight::SEMIBOLD))
                .on_click(cx.listener(move |workspace, _, _, cx|
                {
                    workspace.select_job_dock(tab);
                    cx.notify();
                }))
        }));
        let expand_title = match self.job_dock
        {
            JobDock::Jobs => "작업 펼쳐 보기",
            JobDock::Events => "로그 펼쳐 보기",
            JobDock::Problems => "문제 펼쳐 보기",
        };
        let current = (hidden || self.job_dock != JobDock::Jobs)
            .then(|| self.project.desktop_job_preview(1).into_iter().next()).flatten()
            .filter(|row| hidden || row["active"] == true);
        div().w_full().flex().flex_wrap().justify_between().items_center().px(px(4.))
            .border_b_1().border_color(rgb(DIVIDER)).child(tabs)
            .when_some(current.as_ref(), |bar, row| bar.child(status::current(self, row, cx)))
            .when(!expanded, |bar|
            {
                let origin = Origin::expand(self);
                let id = "job-dock-expand";
                let button = control_frame_base(origin.key(id), expand_title, 2205).accessibility_id(id)
                    .rounded(px(0.)).py(px(4.)).child(expand_title)
                    .hover(|style| style.bg(rgb(0xf0f6ff))).focus(|style| style.bg(rgb(0xe0edff)));
                bar.child(origin.bind(button, cx))
            })
    }

    /// @brief 작업 목록과 같은 명령을 최근 두 행에 연결하고 개정 전체를 접근성 이름으로 제공한다.
    fn dock_jobs(&self, cx: &mut Context<Self>) -> Div
    {
        let jobs = self.project.desktop_job_preview(PREVIEW_COUNT);
        if jobs.is_empty()
        {
            return empty_notice("job-dock-empty", "기록된 작업이 없습니다.");
        }
        div().w_full().flex().flex_col()
            .child(column_header(["작업", "입력 개정", "상태", "다음 동작"], JOB_COLUMNS))
            .children(jobs.iter().enumerate().filter_map(|(index, row)|
            {
                let id = identity(&row["id"])?;
                let task = super::reference::title(row);
                let revision = text(&row["revision"]);
                let status = state(&row["state"]);
                let action = row_action(row);
                let title = format!("{task} · 입력 개정 {revision} · 상태 {status} · {action}");
                let origin = Origin::row(self, row, index);
                let name = format!("job-dock-row-{id}");
                let button = control_frame_base(origin.key(&name), title, 2203 + index as isize).accessibility_id(name)
                    .rounded(px(0.)).px(px(10.)).py(px(2.)).border_t_1().border_color(rgb(DIVIDER))
                    .hover(|style| style.bg(rgb(0xf0f6ff)))
                    .focus(|style| style.bg(rgb(0xe0edff)).border_color(rgb(ACCENT)))
                    .child(columns([&task, revision.split('-').next().unwrap_or(revision), status, action], JOB_COLUMNS));
                Some(origin.bind(button, cx))
            }))
    }

    /// @brief 최근 이벤트의 시각과 범위, 메시지를 실제 기록 순서로 표시한다.
    fn dock_events(&self) -> Div
    {
        let events = self.project.desktop_event_preview(PREVIEW_COUNT);
        if events.is_empty()
        {
            return empty_notice("job-dock-log-empty", "기록된 작업 이벤트가 없습니다.");
        }
        div().w_full().flex().flex_col()
            .child(column_header(["UTC 시각", "범위", "메시지"], EVENT_COLUMNS))
            .children(events.iter().map(|row|
            {
                let time = text(&row["utc"]);
                let scope = super::reference::title(row);
                let message = format!("{}{}", state(&row["state"]), event_details(row));
                let name = format!("{time} · {scope} · {message}");
                let id = format!("job-dock-event-{}-{}", text(&row["job_id"]), row["seq"]);
                div().id(id.clone()).accessibility_id(id)
                    .role(Role::Group).aria_label(name).px(px(10.)).py(px(2.)).border_t_1().border_color(rgb(DIVIDER))
                    .child(columns([time, &scope, &message], EVENT_COLUMNS))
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
        self.open_solver_job(id, window, cx);
    }
}

/// @brief 공통 단추의 자동화 식별자와 키보드 순서를 유지하며 도크 높이에 맞춘다.
fn dock_button(id: &'static str, title: &'static str, order: isize) -> Stateful<Div>
{
    control_frame_base(id, title, order).rounded(px(0.)).py(px(4.))
        .hover(|style| style.bg(rgb(0xf0f6ff)))
        .focus(|style| style.bg(rgb(0xe0edff)))
        .child(title)
}

/// @brief 기록이 없는 경우 머리글 없이 한 줄만 표시한다.
fn empty_notice(id: &'static str, message: &'static str) -> Div
{
    div().px(px(10.)).py(px(3.)).child(label(id, message.to_owned()).text_size(px(13.)).text_color(rgb(INK)))
}

/// @brief 작업과 로그 표의 머리글을 같은 높이와 여백으로 정렬한다.
fn column_header<const COUNT: usize>(cells: [&str; COUNT], widths: [f32; COUNT]) -> Div
{
    columns(cells, widths).px(px(10.)).py(px(2.)).bg(rgb(0xf1f5fa)).font_weight(FontWeight::SEMIBOLD)
}

/// @brief 좁은 창에서도 머리글과 요약 행의 열 순서를 유지한다.
fn columns<const COUNT: usize>(cells: [&str; COUNT], widths: [f32; COUNT]) -> Div
{
    div().w_full().flex().items_start().gap_1()
        .children(cells.into_iter().zip(widths).map(|(text, width)|
            div().w(relative(width)).min_w_0().child(text.to_owned())))
}

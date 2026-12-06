//! @brief Windows 작업 창에서 영속 상태, 이벤트 및 완료한 해석 원본을 연다.

use gpui::{Context, Div, FocusHandle, Role, Window, div, prelude::*, px, relative, rgb};
use serde_json::Value;
use tracewave_core::Project;
use uuid::Uuid;

use super::{Pane, Workspace, control, label, named_control, named_control_frame, section_title};
use crate::orbit::OrbitView;
use crate::output_view::OutputView;
use crate::result_view::ResultView;

mod context;
mod diagnostics;
mod dock;
mod events;
mod log;
pub(super) mod solver_termination;

pub(super) use dock::JobDock;

const PAGE_SIZE: usize = 12;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Filter
{
    #[default]
    All,
    Active,
    Finished,
}

impl Filter
{
    const CHOICES: [(Self, &'static str, &'static str); 3] = [
        (Self::All, "job-filter-all", "전체"),
        (Self::Active, "job-filter-active", "진행 중"),
        (Self::Finished, "job-filter-finished", "종료"),
    ];

    fn includes(self, row: &Value) -> bool
    {
        match self
        {
            Self::All => true,
            Self::Active => row["active"] == true,
            Self::Finished => row["active"] == false,
        }
    }
}

pub(super) struct JobView
{
    selected: Option<Uuid>,
    filter: Filter,
    offset: usize,
    cancel_notice: Option<Uuid>,
    queried: Option<Uuid>,
    log: Option<log::LogView>,
    events: Option<events::EventView>,
    log_focus: FocusHandle,
    pub(super) entry_focus: FocusHandle,
}

impl JobView
{
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self { selected: None, filter: Filter::All, offset: 0, cancel_notice: None, queried: None, log: None, events: None,
            log_focus: cx.focus_handle().tab_index(28).tab_stop(true),
            entry_focus: cx.focus_handle().tab_index(28).tab_stop(true) }
    }

    pub(super) fn render(&self, project: &Project, cx: &mut Context<Workspace>) -> Div
    {
        if let Some(log) = &self.log
        {
            return log.render(project, &self.log_focus, cx);
        }

        if let Some(events) = &self.events
        {
            return events.render(project, cx);
        }

        let jobs = project.desktop_job_list();
        let show_symbols = !crate::preferences::current(cx).hide_status_symbols;
        let matching = jobs.iter().filter(|row| self.filter.includes(row)).collect::<Vec<_>>();
        let count = matching.len();
        let selected_page = self.cancel_notice.and_then(|id| matching.iter()
            .position(|row| identity(&row["id"]) == Some(id)));
        let offset = selected_page.unwrap_or(self.offset).min(count.saturating_sub(1)) / PAGE_SIZE * PAGE_SIZE;
        let page = &matching[offset..(offset + PAGE_SIZE).min(count)];
        let chosen = self.selected.and_then(|id| page.iter().copied().find(|row| identity(&row["id"]) == Some(id)));

        let mut view = div().w_full().flex().flex_col().gap_2().child(section_title("작업과 취소"));
        view = view.child(div().flex().flex_wrap().gap_2().children(Filter::CHOICES.into_iter().enumerate().map(|(index, (filter, id, title))| {
            control(id, title, 28 + index as isize)
                .when(filter == Filter::All, |button| button.track_focus(&self.entry_focus))
                .aria_selected(filter == self.filter)
                .when(filter == self.filter, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |workspace, _, _, cx| {
                    if let Some(view) = workspace.jobs.as_mut()
                    {
                        view.filter = filter;
                        view.offset = 0;
                        view.selected = None;
                        view.cancel_notice = None;
                        view.queried = None;
                        workspace.error = None;
                        cx.notify();
                    }
                }))
        })).child(control("jobs-open-events", "로그와 진단", 31)
            .on_click(cx.listener(|workspace, _, window, cx| workspace.open_job_events(window, cx)))));
        if let Some((id, job)) = self.cancel_notice.and_then(|id| jobs.iter()
            .find(|row| identity(&row["id"]) == Some(id)).map(|row| (id, row)))
        {
            let notice = format!("{} · 작업 {id}", state(&job["state"]));
            view = view.child(div().id("job-cancel-notice").accessibility_id("job-cancel-notice")
                .role(Role::Status).aria_label(notice.clone()).child(notice));
        }
        if count == 0
        {
            return view.child(label("job-list-empty", "이 범위에 접수된 작업이 없습니다.".to_owned()));
        }
        view.child(label("job-list-range", format!("{}–{} / {count}건", offset + 1, offset + page.len())))
            .child(div().w_full().flex().gap_3()
                .child(div().min_w_0().flex_1().flex().flex_col().gap_1()
                    .child(div().id("job-list-columns").accessibility_id("job-list-columns").role(Role::Group)
                        .aria_label("작업, 입력 개정, 현재 단계, 상태, 동작").px_2().py_1().bg(rgb(0xe8eff7))
                        .child(job_columns(["작업", "입력 개정", "현재 단계", "상태", "동작"])))
                    .children(page.iter().enumerate().filter_map(|(index, row)| {
                    let id = identity(&row["id"])?;
                    let revision = text(&row["revision"]);
                    let short_revision = revision.split('-').next().unwrap_or(revision);
                    let phase = state(&row["phase"]);
                    let status = state(&row["state"]);
                    let visible_status = if show_symbols
                    {
                        format!("{} {status}", job_state_symbol(row["state"].as_str()))
                    }
                    else
                    {
                        status.to_owned()
                    };
                    let action = row_action(row);
                    let title = format!("{} · 입력 개정 {revision} · 현재 단계 {phase} · 상태 {status} · {action} · 접수 {}",
                        text(&row["title"]), text(&row["accepted_utc"]));
                    let selected = chosen.is_some_and(|entry| entry["id"] == row["id"]);
                    Some(named_control_frame(format!("job-row-{id}"), title, 32 + index as isize)
                        .aria_selected(selected).when(selected, |button| button.bg(rgb(0xdceaf8)))
                        .child(job_columns([text(&row["title"]), short_revision, phase, &visible_status, action]))
                        .on_click(cx.listener(move |workspace, _, _, cx| {
                            if let Some(view) = workspace.jobs.as_mut()
                            {
                                view.selected = Some(id);
                                view.cancel_notice = None;
                                view.queried = None;
                                workspace.error = None;
                                cx.notify();
                            }
                        })))
                })))
                .when_some(chosen, |panel, row| panel.child(div().w(relative(0.37)).min_w_0()
                    .child(Self::detail(project, row, self.queried, cx)))))
            .child(div().flex().gap_2()
                .when(offset > 0, |line| line.child(page_button("jobs-previous", "이전 작업", 44, offset - PAGE_SIZE, cx)))
                .when(offset + page.len() < count, |line| line.child(page_button("jobs-next", "다음 작업", 45, offset + PAGE_SIZE, cx))))
    }

    fn detail(project: &Project, row: &Value, queried: Option<Uuid>, cx: &mut Context<Workspace>) -> Div
    {
        let title = format!("선택 작업 · {}", text(&row["title"]));
        let mut panel = div().w_full().min_w_0().flex().flex_col().gap_2().border_1().border_color(rgb(0xd0d8e3)).p_3()
            .child(div().id("job-detail-kind").accessibility_id("job-detail-kind").role(Role::Heading)
                .aria_level(2).aria_label(title.clone()).text_lg().child(title))
            .child(label("job-detail-state", format!("상태 {}", state(&row["state"]))))
            .child(label("job-detail-id", format!("작업 {}", text(&row["id"]))))
            .when_some(row["run_id"].as_str().filter(|_| row["solver_run"].is_string()), |panel, id|
                panel.child(label("job-detail-run-id", format!("해석 실행 {id}"))))
            .child(label("job-detail-phase", format!("현재 단계 {}", state(&row["phase"]))))
            .child(label("job-detail-revision", format!("입력 개정 {}", text(&row["revision"]))))
            .child(label("job-detail-current-revision", format!("현재 편집 개정 {}", project.head())));
        let Some(id) = identity(&row["id"]) else
        {
            return panel;
        };
        panel = panel.child(div().flex().flex_wrap().gap_2()
            .when(row["can_cancel"] == true, |actions| actions.child(control("job-request-cancel", "작업 취소", 47)
                .on_click(cx.listener(move |workspace, _, window, cx| workspace.cancel_job_from_list(id, window, cx)))))
            .child(control("job-refresh-state", "현재 상태 조회", 48)
                .on_click(cx.listener(move |workspace, _, _, cx| workspace.refresh_job_from_list(id, cx)))));
        match project.desktop_job_detail(id)
        {
            Ok(detail) =>
            {
                let events = detail["events"].as_array();
                let latest = events.and_then(|events| events.last()).unwrap_or(&Value::Null);
                let current = text(&latest["utc"]);
                let artifacts = detail["artifacts"].as_array().map_or(0, Vec::len);
                let status = format!("상태 {} · 마지막 기록 {current}", state(&detail["state"]));
                panel = panel.when(queried != Some(id), |panel| panel.child(
                        label("job-detail-recent", format!("마지막 기록 {current}"))))
                    .when(queried == Some(id), |panel| panel.child(div().id("job-query-status")
                        .accessibility_id("job-query-status").role(Role::Status)
                        .aria_label(status.clone()).child(status)))
                    .when(row["active"] == true && latest["progress_basis"] == "indeterminate", |panel| panel.child(
                        label("job-detail-progress", "진행률 미제공".to_owned())))
                    .child(context::job_authority("job-detail", &detail, false))
                    .child(label("job-detail-artifacts", format!("기록 산출물 {artifacts}개")))
                    .when_some(detail["native_termination_error"].as_str(), |panel, error| panel.child(
                        label("job-termination-read-error", format!("봉인 종료 근거를 읽을 수 없습니다. {error}"))))
                    .when(detail["native_termination"].is_object(), |panel| panel.child(
                        solver_termination::completed(&detail["native_termination"])))
                    .when_some(solver_termination::failure(latest), |panel, evidence| panel.child(evidence))
                    .when(row["solver_run"].is_string(), |panel| panel.child(log::buttons(id, row, &detail, cx)))
                    .child(section_title("작업 이벤트"))
                    .child(div().id("job-event-list").accessibility_id("job-event-list").role(Role::Group)
                        .aria_label("작업 이벤트").flex().flex_col().gap_1().children(events.into_iter().flatten()
                            .map(|event| {
                                let number = event["seq"].as_u64().unwrap_or_default();
                                let message = format!("{number} · {} · {}{}", state(&event["state"]), text(&event["utc"]),
                                    event_details(event));
                                label(format!("job-event-{number}"), message)
                            })));
            }
            Err(error) =>
            {
                let message = error.to_string();
                panel = panel.child(div().id("job-detail-error").role(Role::Alert).aria_label(message.clone()).child(message));
            }
        }
        panel.when_some(identity(&row["solver_run"]), |panel, run| panel.child(
            control("job-open-solver-result", "이 해석 결과 열기", 46)
                .on_click(cx.listener(move |workspace, _, window, cx| workspace.open_job_result(run, window, cx)))))
            .when(row["cad_ready"] == true, |panel| panel.child(control("job-open-cad-result", "CAD 형상 열기", 46)
                .on_click(cx.listener(move |workspace, _, window, cx| workspace.open_job_cad(id, window, cx)))))
            .when(row["output_ready"] == true, |panel| panel.child(control("job-open-output-record", "출력 기록 열기", 46)
                .on_click(cx.listener(move |workspace, _, window, cx| workspace.open_job_output(id, window, cx)))))
    }
}

impl Workspace
{
    pub(super) fn open_jobs(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.cancel_board_drag(cx);
        self.pane = Pane::Jobs;
        self.job_dock = JobDock::Jobs;
        let jobs = self.jobs.get_or_insert_with(|| JobView::new(cx));
        jobs.log = None;
        jobs.events = None;
        jobs.entry_focus.focus(window, cx);
        self.scroll.set_offset(Default::default());
        self.error = None;
        cx.notify();
    }

    /// @brief 해석 확인 화면에서 가리킨 영속 작업을 상세 보기 대상으로 선택한다.
    pub(crate) fn open_solver_job(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        self.open_jobs(window, cx);
        if let Some(view) = self.jobs.as_mut()
        {
            view.filter = Filter::All;
            let index = self.project.desktop_job_list().iter().position(|row| identity(&row["id"]) == Some(id)).unwrap_or(0);
            view.offset = index / PAGE_SIZE * PAGE_SIZE;
            view.selected = Some(id);
            view.cancel_notice = None;
            view.queried = None;
        }
    }

    fn cancel_job_from_list(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        match self.project.cancel_desktop_job(id)
        {
            Ok(_) =>
            {
                if let Some(view) = self.jobs.as_mut()
                {
                    view.filter = Filter::All;
                    let index = self.project.desktop_job_list().iter().position(|row| identity(&row["id"]) == Some(id)).unwrap_or(0);
                    view.offset = index / PAGE_SIZE * PAGE_SIZE;
                    view.selected = Some(id);
                    view.cancel_notice = Some(id);
                    view.queried = None;
                    view.entry_focus.focus(window, cx);
                    self.scroll.set_offset(Default::default());
                }
                self.error = None;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 실행을 재접수하지 않고 선택 작업의 권위 상태와 이벤트를 다시 읽는다.
    fn refresh_job_from_list(&mut self, id: Uuid, cx: &mut Context<Self>)
    {
        match self.project.desktop_job_detail(id)
        {
            Ok(_) =>
            {
                if let Some(view) = self.jobs.as_mut()
                {
                    view.queried = Some(id);
                }
                self.error = None;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    fn open_job_cad(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        match self.project.desktop_job_cad_mesh(id).and_then(|mesh| OrbitView::new(mesh, &self.project))
        {
            Ok(orbit) =>
            {
                self.orbit = Some(orbit);
                self.mesh_error = None;
                self.error = None;
                self.open_cad_view(window, cx);
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    fn open_job_output(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let output = self.output.get_or_insert_with(|| OutputView::open(&self.project, &self.scroll, window, cx));
        match output.open_job_record(&self.project, id)
        {
            Ok(()) =>
            {
                self.error = None;
                self.pane = Pane::Output;
                self.scroll.set_offset(Default::default());
                if let Some(focus) = self.output_tab_focus.as_ref()
                {
                    focus.focus(window, cx);
                }
                OutputView::watch(self, cx);
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    pub(super) fn open_job_result(&mut self, run: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.results.as_deref().is_some_and(ResultView::has_edit_draft)
        {
            self.error = Some("결과 화면의 편집 초안을 저장하거나 취소한 뒤 다른 해석을 여십시오.".to_owned());
            cx.notify();
            return;
        }
        let mut results = ResultView::open(&self.project, &self.scroll, window, cx);
        if let Some(error) = results.open_completed_job(&self.project, run)
        {
            self.error = Some(error);
        }
        else
        {
            self.results = Some(results);
            self.pane = Pane::Results;
            self.scroll.set_offset(Default::default());
            self.error = None;
            if let Some(focus) = self.results_tab_focus.as_ref()
            {
                focus.focus(window, cx);
            }
        }
        cx.notify();
    }
}

/// @brief 작업 목록의 머리글과 행에 같은 열 폭을 사용한다.
fn job_columns([kind, revision, phase, status, action]: [&str; 5]) -> Div
{
    div().w_full().flex().items_start().gap_2().text_sm()
        .child(div().w(relative(0.26)).max_w(px(190.)).min_w_0().child(kind.to_owned()))
        .child(div().w(relative(0.19)).max_w(px(150.)).min_w_0().child(revision.to_owned()))
        .child(div().w(relative(0.18)).max_w(px(130.)).min_w_0().child(phase.to_owned()))
        .child(div().w(relative(0.15)).max_w(px(110.)).min_w_0().child(status.to_owned()))
        .child(div().flex_1().min_w_0().child(action.to_owned()))
}

/// @brief 행의 상세에서 현재 쓸 수 있는 동작을 안내한다.
fn row_action(row: &Value) -> &'static str
{
    if row["can_cancel"] == true
    {
        "상세 · 취소"
    }
    else if row["solver_run"].is_string() || row["cad_ready"] == true
    {
        "상세 · 결과"
    }
    else if row["output_ready"] == true
    {
        "상세 · 출력"
    }
    else
    {
        "상세"
    }
}

fn page_button(id: &'static str, title: &'static str, index: isize, offset: usize, cx: &mut Context<Workspace>)
    -> gpui::Stateful<Div>
{
    control(id, title, index).on_click(cx.listener(move |workspace, _, window, cx| {
        if let Some(view) = workspace.jobs.as_mut()
        {
            view.offset = offset;
            view.selected = None;
            view.cancel_notice = None;
            view.queried = None;
            view.entry_focus.focus(window, cx);
            cx.notify();
        }
    }))
}

fn identity(value: &Value) -> Option<Uuid>
{
    value.as_str().and_then(|text| Uuid::parse_str(text).ok())
}

fn text(value: &Value) -> &str
{
    value.as_str().unwrap_or("미기록")
}

/// @brief 작업자 시작 또는 종료 이벤트가 기록한 PID를 읽는다.
fn event_pid(event: &Value) -> Option<u64>
{
    event["process_id"].as_u64().or_else(|| event["native_process"]["native_process_id"].as_u64())
}

/// @brief 같은 영속 이벤트를 작업 상세와 검색 결과에서 일관된 설명으로 읽는다.
fn event_details(event: &Value) -> String
{
    let mut message = String::new();
    if let Some(reason) = event["reason"].as_str()
    {
        message.push_str(&format!(" · {reason}"));
    }
    if let Some(pid) = event_pid(event)
    {
        message.push_str(&format!(" · 작업자 PID {pid}"));
    }
    if event["termination_confirmed"] == true
    {
        message.push_str(" · 프로세스 종료 확인");
        if let Some(milliseconds) = event["native_reap_ms"].as_f64()
        {
            message.push_str(&format!(" ({milliseconds:.3} ms)"));
        }
    }
    if event["error"].is_object()
    {
        let code = text(&event["error"]["code"]);
        message.push_str(&format!(" · {code}"));
        if let Some(error) = event["error"]["message_ko"].as_str().or_else(|| event["error"]["message"].as_str())
        {
            let detail = error.strip_prefix(code).and_then(|value| value.strip_prefix(' ')).unwrap_or(error);
            message.push_str(&format!(" {detail}"));
        }
    }
    message
}

fn state(value: &Value) -> &str
{
    job_state_label(value.as_str())
}

/// @brief 색상 대신 작업 상태에 대응하는 글자 기호를 표시한다.
fn job_state_symbol(state: Option<&str>) -> &'static str
{
    match state
    {
        Some("completed") => "✓",
        Some("failed" | "interrupted" | "cancel_requested") => "!",
        Some("cancelled") => "×",
        Some("preparing" | "running" | "postprocessing") => "▶",
        _ => "○",
    }
}

/// @brief 제품의 영속 작업 상태를 화면에서 읽는 이름으로 바꾼다.
pub(crate) fn job_state_label(state: Option<&str>) -> &str
{
    match state
    {
        Some("queued") => "대기",
        Some("preparing") => "준비",
        Some("running") => "실행 중",
        Some("postprocessing") => "후처리",
        Some("cancel_requested") => "취소 요청",
        Some("cancelled") => "취소",
        Some("completed") => "완료",
        Some("failed") => "실패",
        Some("interrupted") => "중단",
        Some(state) => state,
        None => "미기록",
    }
}

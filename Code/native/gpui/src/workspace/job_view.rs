//! @brief 현재 프로젝트에 기록된 작업과 선택한 실행의 원본을 별도로 조회한다.

use gpui::{AccessibleAction, Context, Div, FocusHandle, Role, Stateful, Window, div, prelude::*, px, rgb};
use serde_json::Value;
use std::rc::Rc;
use tracewave_core::Project;
use uuid::Uuid;

use super::{FocusTarget, Pane, Workspace, control, label, named_control, named_control_frame, section_title};
use crate::orbit::OrbitView;
use crate::output_view::OutputView;
use crate::result_view::ResultView;

mod cancellation;
mod context;
mod detail;
mod diagnostics;
mod dock;
mod events;
mod layout;
mod log;
mod navigation;
mod reference;
mod selection;
mod status;
pub(super) mod solver_termination;
#[cfg(test)]
mod tests;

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

    /// @brief 코어가 알리는 진행 여부만 필터로 사용한다.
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

/// @brief 작업의 식별자로 선택을 보존하고 같은 페이지의 행 위치는 초점 이동에만 사용한다.
pub(super) struct JobView
{
    selected: Option<Uuid>,
    reference: reference::Verified,
    filter: Filter,
    offset: usize,
    cancel_generation: Uuid,
    cancel_notice: Option<Uuid>,
    queried: Option<Uuid>,
    artifacts_open: Option<Uuid>,
    log: Option<log::LogView>,
    events: Option<events::EventView>,
    log_focus: FocusHandle,
    filters: [FocusTarget; 3],
    events_focus: FocusTarget,
    rows: [FocusTarget; PAGE_SIZE],
    pages: [FocusTarget; 2],
    detail_focus: FocusTarget,
    open_focus: FocusTarget,
    cancel_focus: FocusTarget,
    refresh_focus: FocusTarget,
    artifacts_focus: FocusTarget,
    back_focus: FocusTarget,
}

impl JobView
{
    /// @brief 작업표와 상세 영역을 그리기 전에 키보드 순서를 한 번만 고정한다.
    fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            selected: None,
            reference: Ok(None),
            filter: Filter::All,
            offset: 0,
            cancel_generation: Uuid::new_v4(),
            cancel_notice: None,
            queried: None,
            artifacts_open: None,
            log: None,
            events: None,
            log_focus: cx.focus_handle().tab_index(28).tab_stop(true),
            filters: std::array::from_fn(|i| FocusTarget::new(28 + i as isize, window, cx)),
            events_focus: FocusTarget::new(31, window, cx),
            rows: std::array::from_fn(|i| FocusTarget::new(32 + i as isize, window, cx)),
            pages: std::array::from_fn(|i| FocusTarget::new(44 + i as isize, window, cx)),
            detail_focus: FocusTarget::new(46, window, cx),
            open_focus: FocusTarget::new(47, window, cx),
            cancel_focus: FocusTarget::new(47, window, cx),
            refresh_focus: FocusTarget::new(48, window, cx),
            artifacts_focus: FocusTarget::new(207, window, cx),
            back_focus: FocusTarget::new(208, window, cx),
        }
    }

    /// @brief 선택한 실행의 로그와 전체 이벤트는 작업표와 별도의 화면으로 연다.
    pub(super) fn render(&self, project: &Project, stacked: bool, cx: &mut Context<Workspace>) -> (Div, Option<Div>)
    {
        let (owner, (body, inspector)) = if let Some(log) = &self.log
        {
            (log.owner, log.render(project, self, cx))
        }
        else if let Some(events) = &self.events
        {
            (events.active_owner(), events.render(project, stacked, cx))
        }
        else
        {
            let (body, inspector) = self.render_jobs(project, cx);
            return (body, Some(inspector));
        };
        // @brief 공개 자동화 이름을 유지하고 선택·검토·로그 쪽마다 하위 접근성 노드를 교체한다.
        let page = div().id(format!("job-record-{owner}")).w_full().min_w_0().child(body);
        (div().w_full().min_w_0().child(page), inspector)
    }

    /// @brief 같은 행을 다시 골라도 이전 취소 명령은 폐기하고 같은 작업의 조회 안내는 보존한다.
    fn select(&mut self, id: Option<Uuid>)
    {
        self.cancel_generation = Uuid::new_v4();
        if self.selected != id || id.is_none()
        {
            self.reference = Ok(None);
            self.cancel_notice = None;
            self.queried = None;
            self.artifacts_open = None;
        }
        self.selected = id;
    }
}

/// @brief 이전 화면에서 늦게 도착한 접근성 명령이 다른 작업이나 로그를 조작하지 않게 한다.
fn command(
    button: Stateful<Div>, owner: Option<Uuid>, cx: &mut Context<Workspace>,
    run: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) -> Stateful<Div>
{
    let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx|
    {
        if workspace.pane == Pane::Jobs && !workspace.has_input_review() && workspace.jobs.as_ref().is_some_and(|jobs|
            jobs.log.is_none() && jobs.events.is_none() && (owner.is_none() || jobs.selected == owner))
        {
            run(workspace, window, cx);
        }
    }));
    let click = activate.clone();
    button.on_click(move |_, window, cx| click(&(), window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
}

/// @brief 행의 상세에서 현재 쓸 수 있는 동작을 안내한다.
fn row_action(row: &Value) -> &'static str
{
    if selection::can_cancel(row)
    {
        "상세 · 취소"
    }
    else if row["state"] == "cancel_requested"
    {
        "상세 · 종료 대기"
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

/// @brief 작업과 입력의 식별자가 비어 있으면 새 식별자를 만들지 않는다.
fn identity(value: &Value) -> Option<Uuid>
{
    value.as_str().and_then(|text| Uuid::parse_str(text).ok())
}

/// @brief 현재 편집값으로 누락된 기록을 대체하지 않는다.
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

/// @brief 요청 완료와 실제 종료에 서로 다른 표시 이름을 적용한다.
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

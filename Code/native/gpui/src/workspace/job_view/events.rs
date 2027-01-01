//! @brief 영속 이벤트만 검색하며 선택 시점 상태와 현재 작업의 상태를 분리한다.

mod access;
mod clipboard;
mod inspector;
mod layout;
mod search;

use search::matches_query;
#[cfg(test)]
mod tests;

use gpui::{ClipboardItem, Context, Div, Entity, KeyDownEvent, Role, Window, div, prelude::*, px, rgb};
use serde_json::Value;
use tracewave_core::Project;
use uuid::Uuid;

use super::{FocusTarget, Workspace, context, control, diagnostics, event_details, identity, label, log, reference, section_title, state, text};
use crate::note::Note;
use crate::workspace::named_control_frame;

pub(super) use access::action;

const PAGE_SIZE: usize = 8;

/// @brief 검색어를 편집해도 실행한 검색의 조건과 선택한 이벤트는 새 검색까지 유지한다.
pub(super) struct EventView
{
    owner: Uuid,
    query: Entity<Note>,
    query_focus: FocusTarget,
    applied: String,
    _query_change: gpui::Subscription,
    rows: Vec<Value>,
    offset: usize,
    selected: Option<usize>,
    verified: reference::Verified,
    copied: bool,
    targets: [FocusTarget; PAGE_SIZE],
    previous: FocusTarget,
    next: FocusTarget,
    copy: FocusTarget,
    review: FocusTarget,
    logs: Vec<FocusTarget>,
    pub(super) diagnostic: Option<diagnostics::Review>,
}

impl EventView
{
    /// @brief 한글 조합을 처리하는 기존 입력과 페이지 크기에 맞춘 실제 행 초점을 만든다.
    fn new(project: &Project, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let query = cx.new(|cx| Note::new("job-events-query", "격자, 작업 번호 또는 메시지 검색", cx).with_tab_index(29));
        let input = query.read(cx).focus.clone();
        let query_change = cx.observe(&query, |_, _, cx| cx.notify());
        Self
        {
            _query_change: query_change,
            owner: Uuid::new_v4(),
            query,
            query_focus: FocusTarget::for_input(input, window, cx),
            applied: String::new(),
            rows: project.desktop_job_events(),
            offset: 0,
            selected: None,
            verified: Ok(None),
            copied: false,
            targets: std::array::from_fn(|index| FocusTarget::new(32 + index as isize, window, cx)),
            previous: FocusTarget::new(40, window, cx),
            next: FocusTarget::new(41, window, cx),
            copy: FocusTarget::new(42, window, cx),
            review: FocusTarget::new(43, window, cx),
            logs: Vec::new(),
            diagnostic: None,
        }
    }

    /// @brief 검토를 열면 표의 명령을 감추고 검토 전용 명령만 허용한다.
    pub(super) fn active_owner(&self) -> Uuid
    {
        self.diagnostic.as_ref().map_or(self.owner, |review| review.owner)
    }

    /// @brief 다른 행에서 늦게 도착하는 명령을 막고 새 결과에는 복사 성공 표시를 옮기지 않는다.
    fn select(&mut self, selected: Option<usize>, project: &Project)
    {
        self.selected = selected;
        self.copied = false;
        self.logs.clear();
        self.refresh_source(project);
    }

    /// @brief 선택과 원문 전환 때마다 현재 파일을 다시 확인하고 이전 화면의 명령은 폐기한다.
    pub(super) fn refresh_source(&mut self, project: &Project)
    {
        self.owner = Uuid::new_v4();
        self.verified = self.selected_event().and_then(|row| identity(&row["job_id"]))
            .map_or(Ok(None), |id| reference::read(project, id));
    }

    /// @brief 이전 선택의 파일이 교체된 경우 로그의 재대조 성공 표시를 폐기한다.
    pub(super) fn verify_source(&self) -> tracewave_core::Result<()>
    {
        let row = self.selected_event().ok_or(tracewave_core::Error::Conflict("선택한 이벤트가 없습니다."))?;
        reference::check(&self.verified, row)
            .map_err(|_| tracewave_core::Error::Integrity("이벤트의 출처를 확인할 수 없습니다. 원본을 복원하고 다시 선택하세요."))
    }

    /// @brief 같은 검증 결과를 출처 표시와 로그 열기 허용 여부에 함께 사용한다.
    fn checked_source(&self, prefix: &str) -> Result<Option<Div>, String>
    {
        let Some(row) = self.selected_event() else
        {
            return Ok(None);
        };
        reference::check(&self.verified, row)?;
        Ok(self.verified.as_ref().ok().and_then(Option::as_ref).map(|origin| reference::summary(prefix, origin)))
    }

    /// @brief 진단과 로그에도 같은 복구 안내를 표시하며 진단 JSON은 그대로 둔다.
    pub(super) fn source(&self, prefix: &str) -> Option<Div>
    {
        self.checked_source(prefix).unwrap_or_else(|message| Some(Self::source_error(prefix, message)))
    }

    /// @brief 오류가 발생하면 기존 실행의 출처 대신 현재 선택에 해당하는 안내를 표시한다.
    fn source_error(prefix: &str, message: String) -> Div
    {
        let id = format!("{prefix}-source-error");
        div().child(div().id(id.clone()).accessibility_id(id).role(Role::Alert)
            .aria_label(message.clone()).child(message).bg(rgb(0xffefed)).text_color(rgb(0x91251e)).p_2())
    }

    /// @brief 닫은 로그와 연결된 이벤트 행을 같은 검색 페이지에서 다시 가리킨다.
    pub(super) fn focus_selection(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        if let Some(index) = self.selected.and_then(|position| position.checked_sub(self.offset))
            && let Some(target) = self.targets.get(index)
        {
            target.focus(window, cx);
        }
        else
        {
            self.focus_query(window, cx);
        }
    }

    /// @brief 선택한 한 이벤트는 표시 중인 페이지에서만 복사 및 진단 검토를 허용한다.
    pub(super) fn selected_event(&self) -> Option<&Value>
    {
        let position = self.selected?;
        if !(self.offset..self.offset + PAGE_SIZE).contains(&position)
        {
            return None;
        }
        self.rows.get(position)
    }

    /// @brief 진단 검토를 닫으면 확정된 검색어와 기존 선택을 그대로 유지한다.
    pub(super) fn focus_query(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.query.read(cx).focus.clone().focus(window, cx);
    }

    /// @brief 확정되지 않은 한글 문자열은 검색에 쓰거나 지우지 않는다.
    fn search(&mut self, project: &Project, cx: &Context<Workspace>) -> bool
    {
        let Some(query) = self.query.read(cx).committed_value() else
        {
            return false;
        };
        self.applied = query.to_owned();
        let query = self.applied.trim().to_lowercase();
        self.rows = project.desktop_job_events();
        if !query.is_empty()
        {
            self.rows.retain(|row| matches_query(row, &query));
        }
        self.offset = 0;
        self.select(None, project);
        true
    }
}

impl Workspace
{
    /// @brief 프로젝트 이벤트를 열고 기존 IME 입력란으로 검색을 시작한다.
    pub(super) fn open_job_events(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(jobs) = self.jobs.as_mut()
        {
            let view = EventView::new(&self.project, window, cx);
            view.focus_query(window, cx);
            jobs.events = Some(view);
            self.select_job_dock(super::JobDock::Events);
            self.error = None;
            self.scroll.set_offset(Default::default());
            cx.notify();
        }
    }

    /// @brief 접근성 버튼과 키보드가 같은 검색 명령을 사용한다.
    fn search_job_events(&mut self, owner: Uuid, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        if self.pane != super::Pane::Jobs || self.has_input_review()
        {
            return false;
        }
        let Some(events) = self.jobs.as_mut().filter(|jobs| jobs.log.is_none()).and_then(|jobs| jobs.events.as_mut()) else
        {
            return false;
        };
        if events.owner != owner || events.diagnostic.is_some() || !events.search(&self.project, cx)
        {
            return false;
        }
        events.focus_query(window, cx);
        self.error = None;
        self.scroll.set_offset(Default::default());
        cx.notify();
        true
    }

    /// @brief 검토와 로그를 닫은 상태에서 명시적으로 선택한 한 이벤트만 복사한다.
    fn copy_job_event(&mut self, request: clipboard::Request, cx: &mut Context<Self>)
    {
        let Some(events) = self.jobs.as_mut().filter(|jobs| jobs.log.is_none()).and_then(|jobs| jobs.events.as_mut()) else
        {
            return;
        };
        if events.diagnostic.is_none() && request.copy(events.owner, events.selected_event(), |item| cx.write_to_clipboard(item))
        {
            events.copied = true;
            cx.notify();
        }
    }
}

/// @brief 추가 설명이 없는 행도 실제 작업 번호와 기록 상태로 식별한다.
fn description(row: &Value) -> String
{
    let details = event_details(row);
    let details = details.trim_start_matches(" · ");
    if details.is_empty()
    {
        format!("이벤트 {} · {}", row["seq"], state(&row["state"]))
    }
    else
    {
        details.to_owned()
    }
}

/// @brief 별도 작업 단계가 기록됐으면 해당 값을 표시한다.
fn event_stage(row: &Value) -> &str
{
    row["phase"].as_str().filter(|phase| row["state"].as_str() != Some(*phase))
        .unwrap_or_else(|| state(&row["state"]))
}

/// @brief 실제 기록의 시각, 작업 범위, 단계와 종료 근거를 하나의 접근성 이름으로 만든다.
fn row_label(row: &Value) -> String
{
    format!("{} · {} · {} · {}", text(&row["utc"]), reference::title(row), event_stage(row), description(row))
}

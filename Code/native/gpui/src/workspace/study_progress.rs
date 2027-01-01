//! @brief 봉인한 격자 연구의 명시 실행과 취소·재개 및 전력 수지 원문을 제공한다.

mod adaptive;
mod grid;
mod layout;
mod power;
#[cfg(test)]
mod tests;

use power::{StudyPower, history::PowerHistory};
use super::{FocusTarget, Pane, Workspace, control, job_state_label, label, named_control, scroll_focus, section_title};
use gpui::{Context, Div, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*};
use serde_json::Value;
use std::time::Duration;
use tracewave_core::{DesktopStudyAction, Project};
use uuid::Uuid;

/// @brief 연구별 현재 선택과 키보드 이동에 사용할 위치를 보관한다.
pub(super) struct StudyProgress
{
    selected: Option<Uuid>,
    generation: Uuid,
    grid: grid::Grid,
    power: Option<StudyPower>,
    power_history: PowerHistory,
    error: Option<String>,
    entry: FocusHandle,
    review_return: FocusTarget,
    setup_return: FocusTarget,
    level_actions: Vec<[FocusTarget; 2]>,
    progress: FocusHandle,
    action: FocusHandle,
    power_focus: FocusHandle,
    table_anchor: ScrollAnchor,
    action_anchor: ScrollAnchor,
    power_anchor: ScrollAnchor,
    _scroll: [Subscription; 3],
}

impl StudyProgress
{
    /// @brief 중앙 작업면에만 표와 작업 명령, 전력 표의 키보드 이동을 등록한다.
    fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let entry = cx.focus_handle().tab_index(33).tab_stop(true);
        let review_return = FocusTarget::new(34, window, cx);
        let setup_return = FocusTarget::new(35, window, cx);
        let progress = cx.focus_handle().tab_index(71).tab_stop(true);
        let action = cx.focus_handle().tab_index(72).tab_stop(true);
        let power_focus = cx.focus_handle().tab_index(89).tab_stop(true);
        let table_anchor = ScrollAnchor::for_handle(scroll.clone());
        let action_anchor = ScrollAnchor::for_handle(scroll.clone());
        let power_anchor = ScrollAnchor::for_handle(scroll.clone());
        let scroll = [
            scroll_focus(&progress, &table_anchor, window, cx),
            scroll_focus(&action, &action_anchor, window, cx),
            scroll_focus(&power_focus, &power_anchor, window, cx),
        ];
        Self { selected:None, generation:Uuid::new_v4(), grid:grid::Grid::default(), power:None,
            power_history:PowerHistory::default(), error:None, entry, review_return, setup_return,
            level_actions:Vec::new(), progress, action, power_focus,
            table_anchor, action_anchor, power_anchor, _scroll:scroll }
    }

    /// @brief 같은 연구를 다시 열 때 원래 결과와 주파수를 확인하고 다른 연구로 이동하면 선택을 해제한다.
    fn select(&mut self, id: Uuid, project: &Project)
    {
        let previous = self.power.take().filter(|power| power.study == id);
        self.power_history.select(id);
        self.selected = Some(id);
        self.generation = Uuid::new_v4();
        self.error = None;
        self.grid.select(project, id);
        if let Some(previous) = previous
        {
            self.read_power(project, id, previous.candidate, previous.run, None);
        }
    }
}

/// @brief 결과가 없는 수준도 원래 순번을 유지해 새 결과를 받았을 때 뒤쪽 단추의 초점이 바뀌지 않는다.
fn level_order(index: usize) -> [isize; 2]
{
    let first = 74 + 2 * index as isize;
    [first, first + 1]
}

/// @brief 연구 선택과 명령을 바꾸지 않고 긴 전력 표와 그 아래의 출처를 읽는다.
fn browse_progress(scroll: &ScrollHandle, key: &str, modified: bool) -> bool
{
    !modified && crate::list_navigation::scroll_detail(scroll, key)
}

/// @brief 봉인된 결과 참조를 확인할 수 있는 후보만 완료에 포함한다.
fn completed_cases(cases: &[Value]) -> usize
{
    cases.iter().filter(|case| identity(&case["result_id"]).is_some()).count()
}

/// @brief 기록이 없을 때 빈 목록을 반환한다.
fn entries(value: &Value) -> &[Value]
{
    value.as_array().map_or(&[], Vec::as_slice)
}

/// @brief 연구와 결과의 고유 식별자를 확인한다.
fn identity(value: &Value) -> Option<Uuid>
{
    Uuid::parse_str(value.as_str()?).ok()
}

/// @brief 값이 기록되지 않은 속성을 명시한다.
fn text(value: &Value) -> &str
{
    value.as_str().unwrap_or("미기록")
}

/// @brief 연구 상태와 개별 작업 단계를 한국어로 표시한다.
pub(crate) fn state(value: &Value) -> &str
{
    match value.as_str()
    {
        Some("ready") => "준비됨",
        Some("resuming") => "재개 중",
        Some("blocked") => "차단",
        other => job_state_label(other),
    }
}

/// @brief 상태 안내와 오류의 접근성 이름을 표시 문구와 맞춘다.
fn message(id: &'static str, role: Role, content: String) -> gpui::Stateful<Div>
{
    div().id(id).accessibility_id(id).role(role).aria_label(content.clone()).child(content)
}

impl Workspace
{
    /// @brief 진행 본문에서 처리한 이동 키만 소비한다. 입력 검토 중에는 기존 키 동작을 유지한다.
    pub(super) fn study_progress_key(&mut self, event: &gpui::KeyDownEvent, _: &mut Window, cx: &mut Context<Self>)
    {
        let key = &event.keystroke;
        if self.pane == Pane::StudyProgress && !self.has_input_review()
            && browse_progress(&self.scroll, &key.key, key.modifiers.modified())
        {
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// @brief 현재 프로젝트에서 봉인한 연구를 열고 사용자가 선택한 상태를 조회한다.
    pub(super) fn open_study_progress(&mut self, requested: Option<Uuid>, window: &mut Window, cx: &mut Context<Self>)
    {
        self.cancel_board_drag(cx);
        self.pane = Pane::StudyProgress;
        let progress = self.study_progress.get_or_insert_with(|| Box::new(StudyProgress::new(&self.scroll, window, cx)));
        let selected = requested.or(progress.selected).or(self.project.desktop_active_grid_study())
            .or_else(|| entries(&self.project.study_list()["studies"]).first().and_then(|row| identity(&row["study_id"])));
        if let Some(id) = selected
        {
            progress.select(id, &self.project);
        }
        self.scroll.set_offset(Default::default());
        progress.entry.focus(window, cx);
        cx.notify();
    }

    /// @brief 사용자가 선택한 연구 명령을 전달하고 활성 작업의 관찰을 시작한다.
    fn control_study_progress(&mut self, id: Uuid, action: DesktopStudyAction, window: &mut Window, cx: &mut Context<Self>)
    {
        match self.project.control_desktop_study(id, action, Uuid::new_v4())
        {
            Ok(_) =>
            {
                if let Some(progress) = &mut self.study_progress
                {
                    progress.error = None;
                    progress.progress.focus(window, cx);
                }
                if self.project.desktop_active_grid_study() == Some(id) && self.study_watch != Some(id)
                {
                    self.watch_study_progress(id, cx);
                }
            }
            Err(error) =>
            {
                if let Some(progress) = &mut self.study_progress
                {
                    progress.error = Some(error.to_string());
                }
            }
        }
        cx.notify();
    }

    /// @brief 연구가 활성 상태인 동안에만 변경 사항을 조회한다.
    fn watch_study_progress(&mut self, id: Uuid, cx: &mut Context<Self>)
    {
        self.study_watch = Some(id);
        cx.spawn(async move |entity, cx| {
            loop
            {
                cx.background_executor().timer(Duration::from_millis(125)).await;
                let active = entity.update(cx, |view, cx| view.poll_study_progress(id, cx)).unwrap_or(false);
                if !active
                {
                    break;
                }
            }
        }).detach();
    }

    /// @brief 완료된 사례가 늘거나 줄면 결과 목록을 다시 읽는다.
    fn poll_study_progress(&mut self, id: Uuid, cx: &mut Context<Self>) -> bool
    {
        if self.study_watch != Some(id)
        {
            return false;
        }
        let before = self.project.desktop_study_progress(id);
        let result = self.project.tick_desktop_study(id).and_then(|()| self.project.desktop_study_progress(id));
        let active = match result
        {
            Ok(report) =>
            {
                if before.as_ref().is_ok_and(|value| *value != report)
                {
                    if let Some(progress) = self.study_progress.as_mut().filter(|view| view.selected == Some(id))
                    {
                        progress.grid.update(&self.project, id, &report);
                    }
                    let done = |value: &Value| completed_cases(entries(&value["cases"]));
                    if before.as_ref().is_ok_and(|value| done(value) != done(&report))
                    {
                        self.refresh_solver_datasets();
                    }
                    cx.notify();
                }
                report["active"] == true
            }
            Err(error) =>
            {
                if let Some(progress) = &mut self.study_progress
                {
                    progress.error = Some(error.to_string());
                    cx.notify();
                }
                false
            }
        };
        if !active
        {
            self.study_watch = None;
        }
        active
    }
}

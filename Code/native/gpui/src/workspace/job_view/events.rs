//! @brief 프로젝트에 저장된 작업 이벤트를 검색하고 선택한 기록을 복사한다.

use gpui::{ClipboardItem, Context, Div, Entity, KeyDownEvent, Role, Window, div, prelude::*, px, relative, rgb};
use serde_json::Value;
use tracewave_core::Project;

use super::{Workspace, context, control, diagnostics, event_details, identity, label, section_title, state, text};
use crate::note::Note;
use crate::workspace::named_control_frame;

const PAGE_SIZE: usize = 8;

pub(super) struct EventView
{
    query: Entity<Note>,
    rows: Vec<Value>,
    offset: usize,
    selected: Option<usize>,
    copied: bool,
    pub(super) diagnostic: Option<diagnostics::Review>,
}

impl EventView
{
    fn new(project: &Project, cx: &mut Context<Workspace>) -> Self
    {
        let query = cx.new(|cx| Note::new("job-events-query", "작업 또는 메시지 검색", cx).with_tab_index(29));
        Self { query, rows: project.desktop_job_events(), offset: 0, selected: None, copied: false, diagnostic: None }
    }

    /// @brief 진단 검토를 닫을 때 검색 입력과 기존 검색 결과로 돌아간다.
    pub(super) fn focus_query(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.query.read(cx).focus.clone().focus(window, cx);
    }

    /// @brief 현재 작업 이벤트에 확정한 검색어를 적용하고 이전 선택을 해제한다.
    fn search(&mut self, project: &Project, cx: &Context<Workspace>) -> bool
    {
        let Some(query) = self.query.read(cx).committed_value() else
        {
            return false;
        };
        let query = query.trim().to_lowercase();
        self.rows = project.desktop_job_events();
        if !query.is_empty()
        {
            self.rows.retain(|row| matches_query(row, &query));
        }
        self.offset = 0;
        self.selected = None;
        self.copied = false;
        true
    }

    pub(super) fn render(&self, project: &Project, cx: &mut Context<Workspace>) -> Div
    {
        if let Some(review) = &self.diagnostic
        {
            return review.render(cx);
        }

        let end = (self.offset + PAGE_SIZE).min(self.rows.len());
        let count = self.rows.len();
        let status = if count == 0
        {
            "일치하는 작업 이벤트가 없습니다.".to_owned()
        }
        else
        {
            format!("{}–{end} / {count}건", self.offset + 1)
        };
        let view = div().w_full().flex().flex_col().gap_2()
            .child(section_title("로그와 진단"))
            .child(control("job-events-back", "작업 목록으로 돌아가기", 28).self_start()
                .on_click(cx.listener(|workspace, _, window, cx| workspace.open_jobs(window, cx))))
            .child(div().child(self.query.clone()).on_key_down(cx.listener(
                |workspace, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "enter" && workspace.search_job_events(window, cx)
                    {
                        cx.stop_propagation();
                    }
                })))
            .child(control("job-events-search", "저장된 이벤트 검색", 30).self_start()
                .on_click(cx.listener(|workspace, _, window, cx| {
                    workspace.search_job_events(window, cx);
                })))
            .child(div().id("job-events-status").accessibility_id("job-events-status").role(Role::Status)
                .aria_label(status.clone()).child(status));

        let selected = self.selected.map(|index| &self.rows[index]);
        let context = selected.map(|row| {
            div().w_1_3().min_w_0().flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
                .child(section_title("작업 문맥"))
                .child(label("job-events-selected", format!("작업 {} · 이벤트 {}", text(&row["job_id"]), row["seq"])))
                .child(label("job-events-run", format!("실행 {}", text(&row["run_id"]))))
                .child(label("job-events-revision", format!("실행 입력 개정 {}", text(&row["revision"]))))
                .child(label("job-events-current", format!("현재 편집 개정 {}", project.head())))
                .child(label("job-events-selected-state", format!("선택 이벤트 상태 {}", state(&row["state"]))))
                .when_some(identity(&row["job_id"]), |panel, id| panel.child(context::read_job_authority(project, id)))
        });
        let list = div().flex_1().min_w_0().flex().flex_col().gap_1()
            .when(count > 0, |list| list.child(div().id("job-events-columns").accessibility_id("job-events-columns")
                .role(Role::Group).aria_label("UTC 시각, 범위, 단계, 설명").px_2().py_1().bg(rgb(0xe8eff7))
                .child(event_columns(["UTC 시각", "범위", "단계", "설명"]))))
            .children(self.rows[self.offset..end].iter().enumerate().map(|(index, row)| {
                let position = self.offset + index;
                let selected = self.selected == Some(position);
                let description = event_details(row);
                let description = description.trim_start_matches(" · ");
                named_control_frame(format!("job-events-row-{}-{}", text(&row["job_id"]), row["seq"]),
                    row_label(row), 32 + index as isize).aria_selected(selected)
                    .when(selected, |button| button.bg(rgb(0xdceaf8)))
                    .child(event_columns([text(&row["utc"]), text(&row["scope"]), event_stage(row), description]))
                    .on_click(cx.listener(move |workspace, _, _, cx| {
                        if let Some(events) = workspace.jobs.as_mut().and_then(|jobs| jobs.events.as_mut())
                        {
                            events.selected = Some(position);
                            events.copied = false;
                            cx.notify();
                        }
                    }))
            }))
            .when_some(selected, |list, row| list.child(div().mt_2().flex().flex_wrap().gap_2()
                .child(control("job-events-copy", "선택 이벤트 복사", 42)
                    .on_click(cx.listener(|workspace, _, _, cx| workspace.copy_job_event(cx))))
                .when_some(identity(&row["job_id"]), |actions, id| actions.child(
                    control("job-events-diagnostics", "진단 묶음 검토", 43)
                        .on_click(cx.listener(move |workspace, _, window, cx| workspace.open_job_diagnostics(id, window, cx)))))))
            .when(self.copied, |list| list.child(div().id("job-events-copied").accessibility_id("job-events-copied")
                .role(Role::Status).aria_label("선택 이벤트를 복사했습니다.").child("선택 이벤트를 복사했습니다.")));
        view.child(div().w_full().flex().gap_3().items_start().child(list).children(context))
            .child(div().flex().gap_2()
                .when(self.offset > 0, |panel| panel.child(page_button("job-events-prev", "이전 이벤트", 40,
                    self.offset - PAGE_SIZE, cx)))
                .when(end < count, |panel| panel.child(page_button("job-events-next", "다음 이벤트", 41, end, cx))))
    }
}

impl Workspace
{
    /// @brief 프로젝트 이벤트를 열고 기존 IME 입력란으로 검색을 시작한다.
    pub(super) fn open_job_events(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(jobs) = self.jobs.as_mut()
        {
            self.job_dock = super::JobDock::Events;
            let view = EventView::new(&self.project, cx);
            view.focus_query(window, cx);
            jobs.events = Some(view);
            self.error = None;
            self.scroll.set_offset(Default::default());
            cx.notify();
        }
    }

    /// @brief 접근성 버튼과 키보드가 같은 검색 명령을 사용한다.
    fn search_job_events(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        let Some(events) = self.jobs.as_mut().and_then(|jobs| jobs.events.as_mut()) else
        {
            return false;
        };
        if !events.search(&self.project, cx)
        {
            return false;
        }
        events.focus_query(window, cx);
        self.scroll.set_offset(Default::default());
        cx.notify();
        true
    }

    /// @brief 명시적으로 선택한 한 이벤트의 표시 내용과 원본 식별자를 복사한다.
    fn copy_job_event(&mut self, cx: &mut Context<Self>)
    {
        let Some(events) = self.jobs.as_mut().and_then(|jobs| jobs.events.as_mut()) else
        {
            return;
        };
        if let Some(index) = events.selected
        {
            let row = &events.rows[index];
            cx.write_to_clipboard(ClipboardItem::new_string(format!(
                "{}\n작업 {}\n이벤트 {}\n실행 {}\n실행 입력 개정 {}",
                row_label(row), text(&row["job_id"]), row["seq"], text(&row["run_id"]), text(&row["revision"]))));
            events.copied = true;
            cx.notify();
        }
    }
}

/// @brief 이벤트 결과 페이지를 옮기고 검색 입력으로 초점을 되돌린다.
fn page_button(id: &'static str, title: &'static str, tab: isize, offset: usize, cx: &mut Context<Workspace>)
    -> gpui::Stateful<Div>
{
    control(id, title, tab).on_click(cx.listener(move |workspace, _, window, cx| {
        if let Some(events) = workspace.jobs.as_mut().and_then(|jobs| jobs.events.as_mut())
        {
            events.offset = offset;
            events.selected = None;
            events.copied = false;
            events.focus_query(window, cx);
            workspace.scroll.set_offset(Default::default());
            cx.notify();
        }
    }))
}

/// @brief 승인안의 작업 이벤트 머리글과 행에 같은 열 폭을 사용한다.
fn event_columns([time, scope, stage, description]: [&str; 4]) -> Div
{
    div().w_full().flex().items_start().gap_2().text_sm()
        .child(div().w(relative(0.23)).max_w(px(159.)).min_w_0().child(time.to_owned()))
        .child(div().w(relative(0.17)).max_w(px(115.)).min_w_0().child(scope.to_owned()))
        .child(div().w(relative(0.12)).max_w(px(82.)).min_w_0().child(stage.to_owned()))
        .child(div().min_w_0().flex_1().child(description.to_owned()))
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
    format!("{} · {} · {}{}", text(&row["utc"]), text(&row["scope"]), event_stage(row), event_details(row))
}

/// @brief 모든 검색어가 표시 행이나 원본 식별자에서 확인되는 이벤트만 선택한다.
fn matches_query(row: &Value, query: &str) -> bool
{
    let haystack = format!("{} {} {} {} {} {} {}", row_label(row), text(&row["job_id"]), text(&row["run_id"]),
        text(&row["revision"]), text(&row["state"]), state(&row["state"]), text(&row["phase"])).to_lowercase();
    query.split_whitespace().all(|term| haystack.contains(term))
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    #[test]
    fn matches_event_labels_and_authoritative_identity()
    {
        let row = json!({"utc":"2026-12-05T23:13:45Z","scope":"STEP 발행","state":"cancelled","phase":"cancelled",
            "job_id":"3992f8db-be4d-4c80-ad6d-1dc9b3a74bb7","termination_confirmed":true});
        assert!(matches_query(&row, "발행 3992f8db 종료"));
        assert!(matches_query(&row, "step cancelled"));
        assert!(!matches_query(&row, "발행 완료"));
    }
}

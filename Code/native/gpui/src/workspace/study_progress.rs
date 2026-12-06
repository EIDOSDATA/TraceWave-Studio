//! @brief 봉인한 격자 연구의 명시 실행과 취소·재개 및 전력 수지 원문을 제공한다.

use super::{Pane, Workspace, control, job_state_label, label, named_control, scroll_focus, section_title};
use crate::result_view::{power_table, table_with_spans};
use gpui::{Context, Div, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*, px, rgb};
use serde_json::{Value, json};
use std::time::Duration;
use tracewave_core::{DesktopStudyAction, Project};
use uuid::Uuid;

pub(super) struct StudyProgress
{
    selected: Option<Uuid>,
    power: Option<StudyPower>,
    error: Option<String>,
    entry: FocusHandle,
    progress: FocusHandle,
    action: FocusHandle,
    power_focus: FocusHandle,
    table_anchor: ScrollAnchor,
    action_anchor: ScrollAnchor,
    power_anchor: ScrollAnchor,
    _scroll: [Subscription; 3],
}

struct StudyPower
{
    candidate: usize,
    frequency: usize,
    report: Value,
}

impl StudyProgress
{
    fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let entry = cx.focus_handle().tab_index(33).tab_stop(true);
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
        Self { selected:None, power:None, error:None, entry, progress, action, power_focus,
            table_anchor, action_anchor, power_anchor, _scroll:scroll }
    }

    pub(super) fn render(&self, project: &Project, has_setup: bool, cx: &mut Context<Workspace>) -> Div
    {
        let study_list = project.study_list();
        let studies = entries(&study_list["studies"]);
        let pane = div().flex().flex_col().gap_2()
            .child(div().id("study-progress-heading").accessibility_id("study-progress-heading").role(Role::Group)
                .aria_label("연구 진행과 전력 수지").track_focus(&self.entry).child(section_title("연구 진행과 전력 수지")))
            .child(div().flex().gap_2()
                .child(control("study-progress-return", "실행 전 검토로 돌아가기", 34)
                    .on_click(cx.listener(|view, _, window, cx| view.open_solver_review(window, cx))))
                .when(has_setup, |pane| pane.child(control("study-progress-setup", "연구 설정으로 돌아가기", 35)
                    .on_click(cx.listener(|view, _, window, cx| view.return_to_grid_study(window, cx))))))
            .when_some(self.error.clone(), |pane, error| pane.child(message("study-progress-error", Role::Alert, error)));
        if studies.is_empty()
        {
            return pane.child(message("study-progress-empty", Role::Status, "저장된 격자 연구가 없습니다.".to_owned()));
        }
        let list = div().w(px(248.)).min_w_0().flex().flex_col().gap_2()
            .child(section_title("저장 연구"))
            .children(studies.iter().enumerate().filter_map(|(index, row)| {
                let id = identity(&row["study_id"])?;
                let title = format!("{} · {}", text(&row["name"]), state(&row["state"]));
                let selected = self.selected == Some(id);
                Some(named_control(format!("study-progress-item-{id}"), title, 36 + index as isize)
                    .aria_selected(selected).when(selected, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(progress) = &mut view.study_progress
                        {
                            progress.select(id);
                        }
                        cx.notify();
                    })))
            }));
        let detail = self.selected.map_or_else(
            || div().child(message("study-progress-select", Role::Status, "저장 연구를 선택하십시오.".to_owned())),
            |id| match project.desktop_study_progress(id)
            {
                Ok(report) => self.detail(id, &report, cx),
                Err(error) => div().child(message("study-progress-read-error", Role::Alert, error.to_string())),
            },
        );
        pane.child(div().flex().gap_3().child(list).child(div().min_w_0().flex_1().child(detail)))
    }

    fn select(&mut self, id: Uuid)
    {
        self.selected = Some(id);
        self.power = None;
        self.error = None;
    }

    fn detail(&self, id: Uuid, report: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let cases = entries(&report["cases"]);
        let completed = cases.iter().filter(|case| case["result_id"].is_string()).count();
        let states = cases.iter().enumerate().map(|(index, row)| {
            let result = if row["result_id"].is_string()
            {
                "봉인됨"
            }
            else
            {
                "대기"
            };
            (format!("study-progress-case-{index}"), vec![format!("{}", index + 1), format!("{} mm", row["grid_mm"]),
                state(&row["prepare"]).to_owned(), state(&row["solve"]).to_owned(), result.to_owned()])
        }).collect();
        let snapshot = &report["snapshot"];
        let details = div().flex().flex_col().gap_2().child(section_title(text(&report["name"]).to_owned()))
            .child(label("study-progress-origin", format!("고정 입력 개정 {} · 현재 저장 개정 {}",
                text(&snapshot["revision_id"]), text(&report["current_revision"]))))
            .child(label("study-progress-snapshot", format!("스냅샷 {}", text(&snapshot["snapshot_id"]))))
            .child(message("study-progress-state", Role::Status, format!("{} · {} / {} 후보 완료", state(&report["state"]), completed, cases.len())))
            .when_some(report["message"].as_str().map(str::to_owned), |pane, detail| pane.child(label("study-progress-message", detail)))
            .child(div().id("study-progress-table-focus").accessibility_id("study-progress-table-focus").role(Role::Group)
                .aria_label("격자 수준과 실제 작업 단계").track_focus(&self.progress).anchor_scroll(Some(self.table_anchor.clone()))
                .child(table_with_spans("study-progress-table", "연구 후보 진행", &["수준", "격자", "준비", "해석", "결과"], &[1, 2, 2, 2, 2], states)))
            .child(self.actions(id, report, cases, cx))
            .children(self.power.as_ref().map(|power| self.power_panel(power, cx)));
        details
    }

    fn actions(&self, id: Uuid, report: &Value, cases: &[Value], cx: &mut Context<Workspace>) -> Div
    {
        let action = match report["state"].as_str()
        {
            Some("ready") => Some(("연구 시작", DesktopStudyAction::Start)),
            Some("running" | "resuming") => Some(("연구 취소", DesktopStudyAction::Cancel)),
            Some("cancelled" | "interrupted" | "failed" | "blocked") => Some(("연구 재개", DesktopStudyAction::Resume)),
            _ => None,
        };
        let job = identity(&report["current_job"]).or_else(|| cases.iter().rev().find_map(|row| identity(&row["job_id"])));
        div().flex().flex_col().gap_2().child(div().id("study-progress-action-focus").anchor_scroll(Some(self.action_anchor.clone()))
            .flex().flex_wrap().gap_2()
            .when_some(action, |pane, (title, action)| pane.child(control("study-progress-command", title, 72).track_focus(&self.action)
                .on_click(cx.listener(move |view, _, window, cx| view.control_study_progress(id, action, window, cx)))))
            .when_some(job, |pane, job| pane.child(control("study-progress-job", "작업 기록 보기", 73)
                .on_click(cx.listener(move |view, _, window, cx| view.open_solver_job(job, window, cx))))))
            .children(cases.iter().enumerate().filter_map(|(index, case)| {
                let run = identity(&case["result_id"])?;
                Some(div().flex().flex_wrap().gap_2()
                    .child(named_control(format!("study-progress-power-{index}"), format!("수준 {} 전력 수지", index + 1), 74 + 2 * index as isize)
                        .on_click(cx.listener(move |view, _, window, cx| view.open_study_power(index, run, window, cx))))
                    .child(named_control(format!("study-progress-result-{index}"), format!("수준 {} 원본 결과 열기", index + 1), 75 + 2 * index as isize)
                        .on_click(cx.listener(move |view, _, window, cx| view.open_job_result(run, window, cx)))))
            }))
    }

    fn power_panel(&self, power: &StudyPower, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let title = format!("수준 {} 전력 수지 표", power.candidate + 1);
        let pane = div().id("study-progress-power-focus").accessibility_id("study-progress-power-focus").role(Role::Group)
            .aria_label(title.clone()).track_focus(&self.power_focus).anchor_scroll(Some(self.power_anchor.clone()))
            .flex().flex_col().gap_2().child(section_title(title));
        let frames = entries(&power.report["rows"]);
        let Some(frame) = frames.get(power.frequency) else
        {
            return pane.child(message("study-progress-power-unavailable", Role::Status, "선택한 후보의 전력 수지는 미기록입니다.".to_owned()));
        };
        let choices = div().flex().flex_wrap().gap_2().children(frames.iter().enumerate().filter_map(|(index, frame)| {
            let frequency = frame["frequency_hz"].as_f64()?;
            let selected = index == power.frequency;
            Some(named_control(format!("study-progress-power-frequency-{index}"), format!("{:.9} GHz 기록", frequency / 1e9), 90 + index as isize)
                .aria_selected(selected).when(selected, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |view, _, _, cx| {
                    if let Some(power) = view.study_progress.as_mut().and_then(|progress| progress.power.as_mut())
                    {
                        power.frequency = index;
                        cx.notify();
                    }
                })))
        }));
        let frequency = frame["frequency_hz"].as_f64().unwrap_or_default();
        let rows = entries(&power.report["table_rows"]).iter().filter(|row| row["frequency_hz"] == frame["frequency_hz"]
            && matches!(row["key"].as_str(), Some("incident" | "reflected" | "accepted" | "radiated" | "residual")))
            .collect::<Vec<_>>();
        pane.when(frames.len() > 1, |pane| pane.child(choices))
            .child(label("study-progress-power-frequency", format!("기록 주파수 {:.9} GHz", frequency / 1e9)))
            .child(power_table(&rows))
            .when(entries(&frame["independent_losses"]).is_empty(), |pane| {
                pane.child(label("study-progress-missing-loss", "유전체·도체 개별 손실 미기록".to_owned()))
            })
    }
}

fn entries(value: &Value) -> &[Value]
{
    value.as_array().map_or(&[], Vec::as_slice)
}

fn identity(value: &Value) -> Option<Uuid>
{
    Uuid::parse_str(value.as_str()?).ok()
}

fn text(value: &Value) -> &str
{
    value.as_str().unwrap_or("미기록")
}

fn state(value: &Value) -> &str
{
    match value.as_str()
    {
        Some("ready") => "준비됨",
        Some("resuming") => "재개 중",
        Some("blocked") => "차단",
        other => job_state_label(other),
    }
}

fn message(id: &'static str, role: Role, content: String) -> gpui::Stateful<Div>
{
    div().id(id).accessibility_id(id).role(role).aria_label(content.clone()).child(content)
}

impl Workspace
{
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
            progress.select(id);
        }
        self.scroll.set_offset(Default::default());
        progress.entry.focus(window, cx);
        cx.notify();
    }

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
                    let done = |value: &Value| entries(&value["cases"]).iter().filter(|row| row["result_id"].is_string()).count();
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

    fn open_study_power(&mut self, index: usize, run: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(progress) = &mut self.study_progress
        {
            let source = json!({"kind":"solver","artifact_id":run});
            match self.project.describe_result(&source).and_then(|detail| self.project.read_pinned_metrics(&detail["source"], &detail["pin"]))
            {
                Ok(power) =>
                {
                    progress.power = Some(StudyPower { candidate:index, frequency:0, report:power });
                    progress.error = None;
                    let focus = progress.power_focus.clone();
                    window.on_next_frame(move |window, cx| {
                        focus.focus(window, cx);
                        window.refresh();
                    });
                }
                Err(error) =>
                {
                    progress.power = None;
                    progress.error = Some(error.to_string());
                }
            }
            cx.notify();
        }
    }
}

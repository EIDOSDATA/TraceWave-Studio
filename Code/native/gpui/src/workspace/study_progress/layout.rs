//! @brief 연구 진행과 전력 수지 작업면을 개정 및 작업 이력 속성과 나란히 배치한다.

use super::{StudyProgress, Workspace, completed_cases, control, entries, identity, label, message, named_control, section_title, state, text};
use super::adaptive::ProgressRange;
use crate::result_view::table_with_spans;
use gpui::{Context, Div, FontWeight, Role, div, prelude::*, px, relative, rgb};
use serde_json::Value;
use tracewave_core::Project;
use uuid::Uuid;

impl StudyProgress
{
    /// @brief 저장 연구 선택을 한 줄에 배치하고 속성은 공통 작업대가 배치하도록 분리한다.
    pub(in crate::workspace) fn render(&self, project: &Project, has_setup: bool, cx: &mut Context<Workspace>) -> (Div, Div)
    {
        let study_list = project.study_list();
        let studies = entries(&study_list["studies"]);
        let pane = div().min_w_0().flex().flex_col().gap_2().text_sm().text_color(rgb(0x20344c))
            .child(div().id("study-progress-heading").accessibility_id("study-progress-heading").role(Role::Group)
                .aria_label("연구 진행과 전력 수지").track_focus(&self.entry).child(section_title("연구 진행과 전력 수지")))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("study-progress-return", "실행 전 검토로 돌아가기", 34)
                    .on_click(cx.listener(|view, _, window, cx| view.open_solver_review(window, cx))))
                .when(has_setup, |pane| pane.child(control("study-progress-setup", "연구 설정으로 돌아가기", 35)
                    .on_click(cx.listener(|view, _, window, cx| view.return_to_grid_study(window, cx))))))
            .when_some(self.error.clone(), |pane, error| pane.child(message("study-progress-error", Role::Alert, error)));
        let inspector = div().min_w_0().flex().flex_col().gap_2().p_3()
            .child(section_title("격자 연구").text_sm().font_weight(FontWeight::SEMIBOLD))
            .child(label("study-progress-count", format!("저장 연구 {}개", studies.len())));
        if studies.is_empty()
        {
            return (pane.child(message("study-progress-empty", Role::Status, "저장된 격자 연구가 없습니다.".to_owned())), inspector);
        }
        let choices = div().flex().flex_wrap().gap_1().border_b_1().border_color(rgb(0xd5deea))
            .children(studies.iter().enumerate().filter_map(|(index, row)|
            {
                let id = identity(&row["study_id"])?;
                let title = format!("{} · {}", text(&row["name"]), state(&row["state"]));
                let selected = self.selected == Some(id);
                Some(named_control(format!("study-progress-item-{id}"), title, 36 + index as isize)
                    .aria_selected(selected).bg(rgb(0xffffff)).border_color(rgb(0xd5deea))
                    .when(selected, |button| button.border_b_2().border_color(rgb(0x1464ce)).text_color(rgb(0x1157b3)))
                    .on_click(cx.listener(move |view, _, _, cx|
                    {
                        if let Some(progress) = &mut view.study_progress
                        {
                            progress.select(id, &view.project);
                        }
                        cx.notify();
                    })))
            }));
        let pane = pane.child(choices);
        let Some(id) = self.selected else
        {
            return (pane.child(message("study-progress-select", Role::Status, "저장 연구를 선택하십시오.".to_owned())), inspector);
        };
        match project.desktop_study_progress(id)
        {
            Ok(report) =>
            {
                let cases = entries(&report["cases"]);
                let power = self.power.as_ref().filter(|power| power.matches(&report));
                let pane = pane.child(case_table(self, cases, &report["field_adaptive"]))
                    .child(progress_bar(&report, cases))
                    .when_some(super::adaptive::baseline(&report), |panel, text|
                    {
                        panel.child(label("study-progress-baseline", text))
                    })
                    .when_some(report["message"].as_str().map(str::to_owned), |pane, detail| pane.child(label("study-progress-message", detail)))
                    .child(self.actions(id, &report, cases, cx));
                let pane = if let Some(power) = power
                {
                    pane.child(self.power_panel(power, cx))
                }
                else
                {
                    let help = if self.power.is_some()
                    {
                        "이전 선택과 결과가 다릅니다. 전력 수지를 다시 선택하십시오."
                    }
                    else if completed_cases(cases) == 0
                    {
                        "전력 수지는 사례의 결과가 봉인된 후 조회할 수 있습니다."
                    }
                    else
                    {
                        "완료된 수준에서 전력 수지를 선택하십시오."
                    };
                    pane.child(message("study-progress-power-prompt", Role::Status, help.to_owned()).p_2().bg(rgb(0xf4f7fb)))
                };
                let inspector = properties(inspector, &report, cases).when_some(power, |panel, power|
                {
                    panel.child(label("study-progress-selected-result", format!("수준 {} 결과 {}", power.candidate + 1, power.run)))
                });
                (pane, inspector)
            }
            Err(error) => (pane.child(message("study-progress-read-error", Role::Alert, error.to_string())), inspector),
        }
    }

    /// @brief 현재 상태에서 가능한 명령만 노출하고 원본 결과와 전력 수지의 대상을 함께 표시한다.
    fn actions(&self, id: Uuid, report: &Value, cases: &[Value], cx: &mut Context<Workspace>) -> Div
    {
        let command = self.study_command(id, report, cx);
        let job = identity(&report["current_job"]).or_else(|| cases.iter().rev().find_map(|row| identity(&row["job_id"])));
        div().flex().flex_col().gap_2().child(div().id("study-progress-action-focus").anchor_scroll(Some(self.action_anchor.clone()))
            .flex().flex_wrap().gap_2()
            .when_some(command, |pane, command| pane.child(command))
            .when(report["field_adaptive"].is_object(), |pane| pane.child(self.report_button(id, cx)))
            .when_some(job, |pane, job| pane.child(control("study-progress-job", "작업 기록 보기", 73)
                .on_click(cx.listener(move |view, _, window, cx| view.open_solver_job(job, window, cx))))))
            .child(div().flex().flex_wrap().gap_2().children(cases.iter().enumerate().filter_map(|(index, case)|
            {
                let run = identity(&case["result_id"])?;
                let selected = self.power.as_ref().is_some_and(|power| power.candidate == index && power.run == run);
                Some(div().flex().flex_wrap().gap_1()
                    .child(named_control(format!("study-progress-power-{index}"), format!("수준 {} 전력 수지", index + 1), 74 + 2 * index as isize)
                        .aria_selected(selected).when(selected, |button| button.bg(rgb(0xe8f2ff)).border_color(rgb(0x1464ce)))
                        .on_click(cx.listener(move |view, _, window, cx| view.open_study_power(id, index, run, window, cx))))
                    .child(named_control(format!("study-progress-result-{index}"), format!("수준 {} 원본 결과 열기", index + 1), 75 + 2 * index as isize)
                        .on_click(cx.listener(move |view, _, window, cx| view.open_job_result(run, window, cx)))))
            })))
    }
}

/// @brief 격자 수준별 준비·해석 상태와 봉인 결과의 존재를 따로 표시한다.
fn case_table(progress: &StudyProgress, cases: &[Value], adaptive: &Value) -> gpui::Stateful<Div>
{
    let states = cases.iter().enumerate().map(|(index, row)|
    {
        let result = if index == 0 && adaptive["baseline_reused"] == true
        {
            "재사용"
        }
        else if identity(&row["result_id"]).is_some()
        {
            "봉인됨"
        }
        else
        {
            "대기"
        };
        let grid = row["grid_mm"].as_f64().map_or_else(|| "미기록".to_owned(), |value| format!("{value} mm"));
        let level = super::adaptive::level_text(adaptive.is_object(), index);
        (format!("study-progress-case-{index}"), vec![level, grid,
            state(&row["prepare"]).to_owned(), state(&row["solve"]).to_owned(), result.to_owned()])
    }).collect();
    let first = if adaptive.is_object()
    {
        3
    }
    else
    {
        1
    };
    div().id("study-progress-table-focus").accessibility_id("study-progress-table-focus").role(Role::Group)
        .aria_label("격자 수준과 실제 작업 단계").track_focus(&progress.progress).anchor_scroll(Some(progress.table_anchor.clone()))
        .border_1().border_color(rgb(0xd5deea)).rounded(px(3.))
        .focus(|style| style.border_color(rgb(0x1464ce)).bg(rgb(0xeff6ff)))
        .child(table_with_spans("study-progress-table", "연구 후보 진행", &["수준", "격자", "준비", "해석", "결과"], &[first, 2, 2, 2, 2], states))
}

/// @brief 전계 연구에서는 기준 실행을 빼고 반복 예산 중 실제로 마친 회차를 나타낸다.
fn progress_bar(report: &Value, cases: &[Value]) -> Div
{
    let ProgressRange { completed, total, summary } = ProgressRange::read(report, cases);
    div().flex().flex_wrap().items_center().gap_3().py_1()
        .child(message("study-progress-state", Role::Status, summary.clone()).text_color(rgb(0x1157b3)).font_weight(FontWeight::SEMIBOLD))
        .when(total > 0, |line|
        {
            line.child(div().id("study-progress-bar").accessibility_id("study-progress-bar").role(Role::ProgressIndicator)
                .aria_label(summary).aria_min_numeric_value(0.).aria_max_numeric_value(total as f64)
                .aria_numeric_value(completed as f64).aria_numeric_value_step(1.)
                .flex_1().h(px(10.)).rounded(px(3.)).bg(rgb(0xe4ebf5))
                .child(div().h_full().w(relative(completed as f32 / total as f32)).rounded(px(3.)).bg(rgb(0x1464ce))))
        })
}

/// @brief 고정한 입력과 현재 저장 개정을 분리하고 작업이 실행 중일 때 닫기의 의미를 안내한다.
fn properties(panel: Div, report: &Value, cases: &[Value]) -> Div
{
    let snapshot = &report["snapshot"];
    let attempts: u64 = cases.iter().filter_map(|row| row["attempt_count"].as_u64()).sum();
    panel.child(label("study-progress-name", text(&report["name"]).to_owned()).font_weight(FontWeight::SEMIBOLD))
        .child(label("study-progress-attempts", format!("준비·해석 시도 {attempts}회")))
        .when(report["active"] == true, |panel|
        {
            panel.child(label("study-progress-active-note", "다른 화면으로 이동해도 연구는 계속됩니다. 본창을 닫으면 작업이 중단되며 다시 열어도 자동으로 재개되지 않습니다.".to_owned()).p_2().bg(rgb(0xf0f5fc)))
        })
        .child(section_title("연구 원본").text_sm().font_weight(FontWeight::SEMIBOLD).pt_2())
        .child(label("study-progress-origin", format!("고정 입력 개정 {} · 현재 저장 개정 {}",
            text(&snapshot["revision_id"]), text(&report["current_revision"]))))
        .child(label("study-progress-snapshot", format!("스냅샷 {}", text(&snapshot["snapshot_id"]))))
}

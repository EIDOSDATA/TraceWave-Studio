//! @brief 연구 사례에 봉인한 결과를 확인하고 선택 주파수의 전력 수지 원문을 표시한다.

use super::{StudyProgress, Workspace, entries, identity, label, message, section_title};
use crate::result_view::power_table;
use crate::workspace::named_control_frame;
use gpui::{Context, Div, Role, Stateful, Window, div, prelude::*, px, rgb};
use serde_json::Value;
use tracewave_core::Project;
use uuid::Uuid;

pub(super) mod history;

/// @brief 현재 선택을 고정 폭 표식과 접근성 이름으로 알리고 옆 단추의 위치를 유지한다.
pub(super) fn choice(id: String, title: String, order: isize, selected: bool) -> Stateful<Div>
{
    let name = if selected
    {
        format!("{title} · 선택됨")
    }
    else
    {
        title.clone()
    };
    let marker = div().size(px(12.)).flex_none().rounded_full().border_1().border_color(rgb(0x536a84))
        .flex().items_center().justify_center()
        .when(selected, |ring| ring.child(div().size(px(6.)).rounded_full().bg(rgb(0x1157b3))));
    named_control_frame(id, name, order).flex().items_center().gap_2()
        .when(selected, |button| button.bg(rgb(0xe8f2ff)).border_color(rgb(0x1464ce)))
        .child(marker).child(title)
}

/// @brief 사례 번호만으로 다른 연구나 변경된 결과를 다시 선택하지 않도록 출처를 함께 보관한다.
pub(super) struct StudyPower
{
    pub(super) study: Uuid,
    pub(super) candidate: usize,
    pub(super) run: Uuid,
    pub(super) frequency: Option<f64>,
    pub(super) report: Value,
}

impl StudyPower
{
    /// @brief 현재 연구와 선택한 수준에 같은 결과가 봉인되어 있는지 확인한다.
    pub(super) fn matches(&self, progress: &Value) -> bool
    {
        identity(&progress["study_id"]) == Some(self.study)
            && entries(&progress["cases"]).get(self.candidate).and_then(|case| identity(&case["result_id"])) == Some(self.run)
    }

    /// @brief 주파수 순서가 달라져도 선택한 기록과 정확히 일치하는 표본만 복원한다.
    pub(super) fn replace_report(&mut self, report: Value) -> Result<(), String>
    {
        if report["source"]["kind"] != "solver" || identity(&report["source"]["artifact_id"]) != Some(self.run)
            || report["pin"].is_null() || (!self.report.is_null()
                && (self.report["source"] != report["source"] || self.report["pin"] != report["pin"]))
        {
            return Err("선택한 연구 결과의 봉인 정보가 다릅니다.".to_owned());
        }
        let frames = entries(&report["rows"]);
        if let Some(hz) = self.frequency
        {
            if !frames.iter().any(|row| frequency(row) == Some(hz))
            {
                return Err("선택했던 주파수 기록을 찾을 수 없습니다. 전력 수지를 다시 선택하십시오.".to_owned());
            }
        }
        else
        {
            self.frequency = frames.iter().find_map(frequency);
        }
        self.report = report;
        Ok(())
    }

    /// @brief 실제 기록한 전력 항목만 전달하고 음수 및 미기록 값을 원문 그대로 유지한다.
    pub(super) fn rows(&self, hz: f64) -> Vec<&Value>
    {
        entries(&self.report["table_rows"]).iter().filter(|row| frequency(row) == Some(hz)
            && matches!(row["key"].as_str(), Some("incident" | "reflected" | "accepted" | "radiated" | "residual"))).collect()
    }
}

/// @brief 주파수가 비어 있는 행을 임의의 0 Hz 기록으로 바꾸지 않는다.
fn frequency(frame: &Value) -> Option<f64>
{
    frame["frequency_hz"].as_f64().filter(|hz| hz.is_finite() && *hz > 0.)
}

impl StudyProgress
{
    /// @brief 주파수별 기록과 전력 단위를 표시하고 개별 손실 미기록 상태를 구분한다.
    pub(super) fn power_panel(&self, power: &StudyPower, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let title = format!("수준 {} 전력 수지 표", power.candidate + 1);
        // 같은 수준에서 주파수만 바꾸면 초점을 유지하고 다른 실행의 이전 단추는 만료한다.
        let pane = div().id(format!("study-power-{}-{}-{}", power.study, power.candidate, power.run))
            .accessibility_id("study-progress-power-focus").role(Role::Group)
            .aria_label(title.clone()).track_focus(&self.power_focus).anchor_scroll(Some(self.power_anchor.clone()))
            .flex().flex_col().gap_2().child(section_title(title).text_sm());
        let frames = entries(&power.report["rows"]);
        let Some((hz, frame)) = power.frequency.and_then(|hz| frames.iter().find(|row| frequency(row) == Some(hz)).map(|frame| (hz, frame))) else
        {
            return pane.child(message("study-progress-power-unavailable", Role::Status, "선택한 후보의 전력 수지는 미기록입니다.".to_owned()));
        };
        let (study, run, candidate, generation) = (power.study, power.run, power.candidate, self.generation);
        let choices = div().flex().flex_wrap().gap_2().children(frames.iter().enumerate().filter_map(|(index, frame)|
        {
            let value = frequency(frame)?;
            let selected = value == hz;
            let button = choice(format!("study-progress-power-frequency-{index}"),
                format!("{:.9} GHz 기록", value / 1e9), 90 + index as isize, selected);
            Some(Workspace::study_button(button, cx, move |view, window, cx|
            {
                if !view.showing_study(study, generation)
                {
                    return;
                }
                if let Some(progress) = &view.study_progress
                    && let Some(current) = &progress.power
                    && current.study == study && current.candidate == candidate && current.run == run
                    && entries(&current.report["rows"]).iter().any(|row| frequency(row) == Some(value))
                {
                    view.open_study_power(study, candidate, run, Some(value), window, cx);
                }
            }))
        }));
        pane.when(frames.len() > 1, |pane| pane.child(choices))
            .child(label("study-progress-power-frequency", format!("기록 주파수 {:.9} GHz", hz / 1e9)))
            .child(power_table(&power.rows(hz)))
            .when(entries(&frame["independent_losses"]).is_empty(), |pane|
            {
                pane.child(label("study-progress-missing-loss", "유전체·도체 개별 손실 미기록".to_owned()))
            })
    }
}

impl Workspace
{
    /// @brief 새 표를 그린 뒤에도 같은 수준의 선택이 유효할 때만 초점을 복원한다.
    pub(super) fn open_study_power(&mut self, study: Uuid, index: usize, run: Uuid, requested: Option<f64>,
        window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(progress) = &mut self.study_progress else
        {
            return;
        };
        progress.generation = Uuid::new_v4();
        let generation = progress.generation;
        progress.read_power(&self.project, study, index, run, requested);
        cx.on_next_frame(window, move |view, window, cx|
        {
            if view.showing_study(study, generation) && let Some(progress) = &view.study_progress
            {
                if progress.power.is_some()
                {
                    if requested.is_some()
                    {
                        return;
                    }
                    progress.power_focus.focus(window, cx);
                }
                else
                {
                    view.scroll.set_offset(Default::default());
                    progress.entry.focus(window, cx);
                }
                window.refresh();
            }
        });
        cx.notify();
    }
}

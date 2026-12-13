//! @brief 연구 사례에 봉인한 결과를 확인하고 선택 주파수의 전력 수지 원문을 표시한다.

use super::{Pane, StudyProgress, Workspace, entries, identity, label, message, named_control, section_title};
use crate::result_view::power_table;
use gpui::{Context, Div, Role, Window, div, prelude::*, rgb};
use serde_json::{Value, json};
use tracewave_core::Project;
use uuid::Uuid;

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

    /// @brief 기존 결과는 처음 읽은 원본과 봉인 정보로 조회하며 새 선택에서만 원본을 지정한다.
    pub(super) fn reload(&mut self, project: &Project, study: Uuid) -> Result<(), String>
    {
        let progress = project.desktop_study_progress(study).map_err(|error| error.to_string())?;
        if !self.matches(&progress)
        {
            return Err("연구 또는 사례 결과가 달라졌습니다. 전력 수지를 다시 선택하십시오.".to_owned());
        }
        let report = if self.report.is_null()
        {
            let source = json!({"kind":"solver","artifact_id":self.run});
            let detail = project.describe_result(&source).map_err(|error| error.to_string())?;
            project.read_pinned_metrics(&detail["source"], &detail["pin"])
        }
        else
        {
            project.read_pinned_metrics(&self.report["source"], &self.report["pin"])
        }.map_err(|error| error.to_string())?;
        self.replace_report(report)
    }

    /// @brief 주파수 순서가 달라져도 선택한 기록과 정확히 일치하는 표본만 복원한다.
    pub(super) fn replace_report(&mut self, report: Value) -> Result<(), String>
    {
        if report["source"]["kind"] != "solver" || identity(&report["source"]["artifact_id"]) != Some(self.run)
            || report["pin"].is_null() || (!self.report.is_null() && self.report["pin"] != report["pin"])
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
        let pane = div().id("study-progress-power-focus").accessibility_id("study-progress-power-focus").role(Role::Group)
            .aria_label(title.clone()).track_focus(&self.power_focus).anchor_scroll(Some(self.power_anchor.clone()))
            .flex().flex_col().gap_2().child(section_title(title).text_sm());
        let frames = entries(&power.report["rows"]);
        let Some((hz, frame)) = power.frequency.and_then(|hz| frames.iter().find(|row| frequency(row) == Some(hz)).map(|frame| (hz, frame))) else
        {
            return pane.child(message("study-progress-power-unavailable", Role::Status, "선택한 후보의 전력 수지는 미기록입니다.".to_owned()));
        };
        let (study, run) = (power.study, power.run);
        let choices = div().flex().flex_wrap().gap_2().children(frames.iter().enumerate().filter_map(|(index, frame)|
        {
            let value = frequency(frame)?;
            let selected = value == hz;
            Some(named_control(format!("study-progress-power-frequency-{index}"), format!("{:.9} GHz 기록", value / 1e9), 90 + index as isize)
                .aria_selected(selected).when(selected, |button| button.bg(rgb(0xe8f2ff)).border_color(rgb(0x1464ce)))
                .on_click(cx.listener(move |view, _, _, cx|
                {
                    if let Some(power) = view.study_progress.as_mut().and_then(|progress| progress.power.as_mut())
                        && power.study == study && power.run == run
                        && entries(&power.report["rows"]).iter().any(|row| frequency(row) == Some(value))
                    {
                        power.frequency = Some(value);
                        cx.notify();
                    }
                })))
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
    /// @brief 선택한 결과를 다시 확인하고 연구를 바꾸지 않은 경우에만 전력 표로 초점을 이동한다.
    pub(super) fn open_study_power(&mut self, study: Uuid, index: usize, run: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(progress) = &mut self.study_progress else
        {
            return;
        };
        if self.pane != Pane::StudyProgress || progress.selected != Some(study)
        {
            return;
        }
        let mut power = progress.power.take().filter(|power| power.study == study && power.candidate == index && power.run == run)
            .unwrap_or(StudyPower { study, candidate:index, run, frequency:None, report:Value::Null });
        match power.reload(&self.project, study)
        {
            Ok(()) =>
            {
                progress.power = Some(power);
                progress.error = None;
                cx.on_next_frame(window, move |view, window, cx|
                {
                    if view.pane == Pane::StudyProgress && let Some(progress) = &view.study_progress
                        && progress.power.as_ref().is_some_and(|current| current.study == study && current.run == run)
                    {
                        progress.power_focus.focus(window, cx);
                        window.refresh();
                    }
                });
            }
            Err(error) =>
            {
                progress.error = Some(error);
            }
        }
        cx.notify();
    }
}

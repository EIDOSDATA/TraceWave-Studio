//! @brief 저장한 최대 차이의 두 원문을 보고서 안에서 대조하고 같은 수준 쌍으로 돌아간다.

mod details;
#[cfg(test)]
mod tests;

use super::{LEVELS, Selection, StudyView, Tab, Workspace, array, identity, problem};
use crate::result_view::workbench::command;
use crate::workspace::{FocusTarget, control, named_control};
use gpui::{Context, Div, Role, Window, div, prelude::*, rgb};
use serde_json::Value;

/// @brief 일반 결과 창의 사용자 채널과 마커를 건드리지 않고 한 쌍만 보관한다.
pub(super) struct Peak
{
    buttons: [FocusTarget; LEVELS - 1],
    heading: FocusTarget,
    retry: FocusTarget,
    close: FocusTarget,
    opened: Option<(usize, Result<Value, String>)>,
}

impl Peak
{
    /// @brief 마지막 인접 쌍 다음에 제목과 복구 조작을 둔다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            buttons: std::array::from_fn(|index| FocusTarget::new(60 + index as isize, window, cx)),
            heading: FocusTarget::new(65, window, cx),
            retry: FocusTarget::new(66, window, cx),
            close: FocusTarget::new(67, window, cx),
            opened: None,
        }
    }

    /// @brief 보고서를 다시 선택하거나 대조를 닫으면 원문과 오류를 함께 지운다.
    pub(super) fn clear(&mut self)
    {
        self.opened = None;
    }

    /// @brief 뒤늦게 도착한 키 입력이 다른 쌍의 확인 결과를 덮지 않게 한다.
    fn index(&self) -> Option<usize>
    {
        self.opened.as_ref().map(|(index, _)| *index)
    }
}

/// @brief 두 완료 실행과 최대 차이 위치가 모두 있는 쌍만 선택할 수 있다.
fn levels(report: &Value, pair: &Value) -> Option<String>
{
    let cases = array(&report["cases"]);
    let level = |key: &str| -> Option<usize>
    {
        let index = usize::try_from(pair[key].as_u64()?).ok()?;
        let case = cases.get(index)?;
        identity(&case["result_id"])?;
        (case["phase"] == "done").then_some(index)
    };
    let left = level("left")?;
    let right = level("right")?;
    let metrics = if report["specification"]["field_adaptive"].is_object()
    {
        pair["worst_frequency_hz"].as_f64()?;
        pair
    }
    else
    {
        let stored = &pair["port"]["metrics"];
        stored["worst_s11_frequency_hz"].as_f64()?;
        stored
    };
    metrics["max_s11_complex_delta"].as_f64()?;
    (left + 1 == right).then(|| format!("수준 {}–{}", left + 1, right + 1))
}

impl StudyView
{
    /// @brief 원문 확인과 재시도에서 같은 보고서와 행을 다시 검증한다.
    fn peak_button(&self, index: usize, label: &str, cx: &mut Context<Workspace>) -> Div
    {
        let selected = self.selected;
        let artifact = self.report["assessment_artifact"].clone();
        let prior = self.peak.index();
        let (target, button) = if prior.is_some()
        {
            (&self.peak.retry, control("study-peak-retry", "원문 다시 확인", 66))
        }
        else
        {
            let button = named_control(format!("study-peak-open-{index}"),
                format!("{label} · 최대 차이 원문"), 60 + index as isize);
            (&self.peak.buttons[index], button)
        };
        target.track(command(button, cx, move |view, project|
        {
            let study = &mut view.study;
            let Some(Selection::Native(id)) = selected else
            {
                return None;
            };
            if view.tab != Tab::Studies || study.selected != selected || study.peak.index() != prior
                || study.report["assessment_artifact"] != artifact
            {
                return None;
            }
            let proof = project.desktop_study_peak(id, &artifact, index).map_err(|error| error.to_string());
            study.peak.opened = Some((index, proof));
            Some(study.peak.heading.handle())
        }))
    }

    /// @brief 대조를 닫으면 표의 원래 두 수준으로 초점을 돌린다.
    pub(super) fn peak_panel(&self, cx: &mut Context<Workspace>) -> Div
    {
        let pairs = array(&self.report["assessment"]["comparisons"]);
        let Some((index, result)) = &self.peak.opened else
        {
            let buttons = pairs.iter().take(self.peak.buttons.len()).enumerate().filter_map(|(index, pair)|
            {
                let title = levels(&self.report, pair)?;
                Some(self.peak_button(index, &title, cx))
            });
            return div().flex().flex_wrap().gap_2().children(buttons);
        };
        let selected = self.selected;
        let index = *index;
        let pair = &pairs[index];
        let label = levels(&self.report, pair).unwrap_or_default();
        let title = match result
        {
            Ok(value) => format!("{label} · 복소 S11 원문 · {}", super::ghz(&value["frequency_hz"])),
            Err(_) => format!("{label} · 복소 S11 원문 확인 실패"),
        };
        let heading = div().id("study-peak-heading").accessibility_id("study-peak-heading")
            .role(Role::Group).aria_label(title.clone()).pl_2().border_l_2().border_color(rgb(0xd5deea))
            .focus(|style| style.border_color(rgb(0x1464ce)).bg(rgb(0xf0f5fc))).child(title);
        let panel = div().min_w_0().w_full().flex().flex_col().gap_2()
            .child(self.peak.heading.track_section(heading));
        let panel = match result
        {
            Ok(proof) => panel.child(details::render(&self.report, pair, proof)),
            Err(error) => panel.child(problem("study-peak-problem",
                &format!("두 실행을 대조할 수 없습니다. 원본을 복구하고 다시 확인하세요. {error}"))),
        };
        let close = control("study-peak-close", "수준 쌍으로 돌아가기", 67);
        let close = self.peak.close.track(command(close, cx, move |view, _|
        {
            let study = &mut view.study;
            if view.tab != Tab::Studies || study.selected != selected || study.peak.index() != Some(index)
            {
                return None;
            }
            study.peak.clear();
            Some(study.peak.buttons[index].handle())
        }));
        panel.child(div().flex().flex_wrap().gap_2().child(self.peak_button(index, &label, cx)).child(close))
    }
}

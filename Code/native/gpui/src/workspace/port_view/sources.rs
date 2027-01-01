//! @brief 설계 급전·선택 결과의 기준면과 PCB 채택 원문을 저장한 개정에 맞춰 확인한다.

use super::{FocusTarget, PortView, QUANTITIES, Workspace, control, field, label, rows, section_title, text, uuid};
use crate::result_view::{PortResultReference, ResultView};
use gpui::{Context, Div, Window, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

mod adoption;
mod assignment;
mod band;
mod controls;
mod details;
mod samples;
mod table;

#[cfg(test)]
mod tests;

const DESIGN_POLICY: &str = "급전은 저장한 설계 조건입니다. 설계와 해석에는 계측기 연결이 필요 없습니다.";
const MEASUREMENT_EVIDENCE: &str = "실측 자료와 대조할 때만 동일 시료의 실장 정보와 교정 기록, 측정 기준면을 확인하세요.";

pub(super) struct SourcesView
{
    generation: Uuid,
    show_details: bool,
    return_from_results: bool,
    source: Option<assignment::Source>,
    result: Option<samples::Reading>,
    result_button: FocusTarget,
    details_button: FocusTarget,
    details_heading: FocusTarget,
    close_button: FocusTarget,
    sample: FocusTarget,
    moves: [FocusTarget; 4],
}

impl SourcesView
{
    /// @brief 결과 선택과 표본 이동, 원문 열기와 복귀에 각각 독립된 초점을 둔다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            generation: Uuid::new_v4(),
            show_details: false,
            return_from_results: false,
            source: None,
            result: None,
            result_button: FocusTarget::new(89, window, cx),
            details_button: FocusTarget::new(95, window, cx),
            details_heading: FocusTarget::new(96, window, cx),
            close_button: FocusTarget::new(97, window, cx),
            sample: FocusTarget::new(90, window, cx),
            moves: std::array::from_fn(|index| FocusTarget::new(91 + index as isize, window, cx)),
        }
    }

    /// @brief 급전 또는 개정을 바꾸면 이전 채택 근거와 표본을 남기지 않는다.
    pub(super) fn reset(&mut self)
    {
        self.generation = Uuid::new_v4();
        self.show_details = false;
        self.return_from_results = false;
        self.source = None;
        self.result = None;
    }

    /// @brief 급전과 정규화 값은 서로 다른 원본임을 밝히고 실물 조건을 유추하지 않는다.
    pub(super) fn render(
        &self, port: &Value, revision: &Value, results: Option<&ResultView>, cx: &mut Context<Workspace>,
    ) -> Div
    {
        let selected = reference(results, uuid(&port["id"]), revision);
        let (table, evidence) = self.table(port, selected);
        let panel = div().id(format!("port-sources-{}", self.generation))
            .w_full().min_w_0().flex().flex_col().gap_2()
            .child(section_title(format!("{}의 기준 정보", text(&port["name"]))))
            .child(label("port-reference-policy", DESIGN_POLICY.to_owned()))
            .child(self.result_controls(port, table, cx))
            .child(evidence)
            .child(label("port-reference-physical-evidence", MEASUREMENT_EVIDENCE.to_owned())
                .p_2().bg(rgb(0xeaf3ff)).text_color(rgb(0x174d91)))
            .child(self.details_button.track(self.details_toggle(cx)));
        div().w_full().min_w_0().child(panel.when(self.show_details, |panel|
            panel.child(self.details(port, revision, cx))))
    }
}

/// @brief 동일 이름이나 위치가 아닌 선택한 급전의 UUID로 결과를 연결한다.
fn reference<'a>(results: Option<&'a ResultView>, port: Option<Uuid>, revision: &Value) -> PortResultReference<'a>
{
    match (results, port)
    {
        (Some(view), Some(id)) => view.port_result_reference(id, revision),
        _ => PortResultReference::NoResult,
    }
}

impl PortView
{
    /// @brief 저장 전 변경 검토와 다른 편집기는 기존 설계 배치를 유지한다.
    pub(in crate::workspace) fn reference_page(&self) -> bool
    {
        self.showing_sources() && !self.review_open && self.selected.is_some()
    }

    /// @brief 새 포트나 결과를 선택한 순간에만 원문을 검증하고 이전 화면의 표본과 구분한다.
    pub(in crate::workspace) fn prepare_reference(
        &mut self, project: &Project, results: Option<&ResultView>, window: &mut Window, cx: &mut Context<Workspace>,
    )
    {
        if !self.showing_sources() || self.review_open
        {
            return;
        }
        let (Some(id), Some(saved)) = (self.selected, uuid(&self.report["revision_id"])) else
        {
            self.sources.reset();
            return;
        };
        let Some(port) = rows(&self.report["ports"]).iter().find(|item| uuid(&item["id"]) == Some(id)) else
        {
            self.sources.reset();
            return;
        };
        let sources = &mut self.sources;
        if sources.source.as_ref().is_none_or(|entry| entry.port != id || entry.saved != saved)
        {
            sources.generation = Uuid::new_v4();
            sources.source = Some(assignment::Source::read(project, id, saved, port));
        }
        let selected = reference(results, Some(id), &self.report["revision_id"]);
        if let PortResultReference::Matching { result, .. } = selected
        {
            if sources.result.as_ref().is_none_or(|entry| !entry.matches(project, id, saved, result))
            {
                sources.generation = Uuid::new_v4();
                sources.result = Some(samples::Reading::read(project, id, saved, result));
            }
        }
        else if sources.result.take().is_some()
        {
            sources.generation = Uuid::new_v4();
        }
        if std::mem::take(&mut sources.return_from_results)
        {
            let generation = sources.generation;
            cx.on_next_frame(window, move |workspace, window, cx|
            {
                if let Some(ports) = &workspace.port_view
                    && ports.reference_page() && ports.selected == Some(id) && ports.sources.generation == generation
                {
                    ports.sources.result_button.focus(window, cx);
                }
            });
        }
    }
}

/// @brief 현재 입력 방식별 상태를 수치 옆에 표시한다.
fn input_status<'a>(port: &'a Value, key: &str) -> &'a str
{
    match text(field(port, &format!("{key}.status")))
    {
        "user_entered" => "사용자 입력",
        "source_default" => "출처 기본값",
        "estimated" => "추정",
        "missing" => "미정",
        other => other,
    }
}

/// @brief 저장한 표시 단위를 그대로 사용하고 유효한 값이 없으면 미정으로 표시한다.
fn quantity_value(port: &Value, key: &str) -> String
{
    let Some(value) = field(port, &format!("{key}.value")).as_str().filter(|value| !value.is_empty()) else
    {
        return "미정".to_owned();
    };
    format!("{value} {}", text(field(port, &format!("{key}.unit"))))
}

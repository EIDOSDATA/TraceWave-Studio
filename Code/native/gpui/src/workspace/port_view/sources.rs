//! @brief 설계에 저장한 급전 출처와 사용자가 선택한 결과의 기준 정보를 조회한다.

use super::{QUANTITIES, Workspace, control, field, label, rows, section_title, text, uuid};
use crate::result_view::{PortResultReference, ResultView};
use gpui::{Context, Div, FocusHandle, KeyDownEvent, Role, Window, div, prelude::*, rgb};
use serde_json::Value;

pub(super) struct SourcesView
{
    show_details: bool,
    details_button: FocusHandle,
    details_heading: FocusHandle,
}

impl SourcesView
{
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self { show_details: false, details_button: cx.focus_handle().tab_index(90).tab_stop(true),
            details_heading: cx.focus_handle().tab_index(92).tab_stop(true) }
    }

    pub(super) fn reset(&mut self)
    {
        self.show_details = false;
    }

    pub(super) fn render(&self, port: &Value, revision: &Value, results: Option<&ResultView>, cx: &mut Context<Workspace>) -> Div
    {
        let result = match (results, uuid(&port["id"]))
        {
            (Some(view), Some(id)) => view.port_result_reference(id, revision),
            _ => PortResultReference::NoResult,
        };
        let resistance = quantity_value(port, "resistance");
        let status = input_status(port, "resistance");
        let caption = if resistance == status { resistance } else { format!("{resistance} · {status}") };
        div().flex().flex_col().gap_2().child(section_title(format!("{}의 기준 정보", text(&port["name"]))))
            .child(label("port-source-physical-resistance", format!("물리 포트 저항 · {caption}")))
            .child(self.result_reference(result, cx))
            .child(label("port-design-reference-plane", format!("급전 기준면 · {}", text(&port["reference_plane"]))))
            .child(label("port-connector-state", "실장 커넥터 · 미정".to_owned()))
            .child(label("port-measurement-reference-plane", "측정 기준면 / 교정 · 미정".to_owned()))
            .child(control("port-source-details-open", "출처 상세 열기", 90).track_focus(&self.details_button)
                .aria_expanded(self.show_details)
                .on_click(cx.listener(|view, _, window, cx| view.toggle_port_source_details(window, cx))))
            .when(self.show_details, |panel| panel.child(self.details(port, revision, cx)))
    }

    fn result_reference(&self, result: PortResultReference<'_>, cx: &mut Context<Workspace>) -> Div
    {
        let card = div().flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
            .child(section_title("결과 정규화 Z0"));
        let card = match result
        {
            PortResultReference::NoResult => card.child(label("port-result-z0-state", "결과에서 별도 선택 · 미정".to_owned())),
            PortResultReference::Unmatched => card.child(label("port-result-z0-state", "선택 결과에 이 급전의 고유 ID가 없습니다.".to_owned())),
            PortResultReference::Matching { result, plane, z0, frequency, variable, revision_title } =>
            {
                let sample = frequency.as_f64().map_or("첫 표본".to_owned(), |hz| format!("첫 표본 {hz} Hz"));
                card.child(label("port-result-z0-sample", format!("{sample} · {z0}")))
                    .when(variable, |card| card.child(label("port-result-z0-variable", "주파수에 따라 달라지는 Z0는 결과의 표본별로 조회하십시오.".to_owned())))
                    .child(label("port-result-reference-plane", format!("결과 기준면 · {}", text(plane))))
                    .child(label("port-result-z0-name", format!("결과 · {}", text(&result["label"]))))
                    .child(label("port-result-z0-revision", format!("{revision_title} {}", text(&result["source_revision"]["id"]))))
            }
        };
        card.child(div().flex().child(control("port-open-result-reference", "결과에서 Z0 보기", 89)
            .on_click(cx.listener(|view, _, window, cx| view.open_port_reference_results(window, cx)))))
    }

    fn details(&self, port: &Value, revision: &Value, cx: &mut Context<Workspace>) -> Div
    {
        div().flex().flex_col().gap_2().p_2().border_1().border_color(rgb(0xd0d8e3))
            .child(div().id("port-source-details-heading").accessibility_id("port-source-details-heading")
                .role(Role::Group).aria_label("저장 급전 출처 상세").track_focus(&self.details_heading)
                .child(section_title("저장 급전 출처 상세")))
            .child(label("port-source-revision", format!("입력 개정 {}", text(revision))))
            .child(label("port-source-port-id", format!("급전 ID {}", text(&port["id"]))))
            .child(div().flex().flex_col().gap_1()
                .child(section_title("저장 급전 기준면"))
                .child(label("port-source-plane-value", text(&port["reference_plane"]).to_owned()))
                .child(label("port-source-plane-path", format!("입력 경로 ports.{}.reference_plane", text(&port["id"])))))
            .children(QUANTITIES.into_iter().map(|(key, title)| {
                let refs = rows(&port["sources"][key]);
                let method = match field(port, &format!("{key}.mode")).as_str()
                {
                    Some("value") => "직접 입력",
                    Some("parameter") => "매개변수 참조",
                    _ => "미정",
                };
                let parameter = field(port, &format!("{key}.parameter_id")).as_str().filter(|value| !value.is_empty());
                let value = quantity_value(port, key);
                let status = input_status(port, key);
                let caption = if value == method && method == status { value } else { format!("{value} · {method} · {status}") };
                div().flex().flex_col().gap_1().child(section_title(format!("{title} 출처")))
                    .child(label(format!("port-source-{key}-value"), caption))
                    .child(label(format!("port-source-{key}-path"), format!("입력 경로 ports.{}.{key}", text(&port["id"]))))
                    .when_some(parameter, |row, id| row.child(label(format!("port-source-{key}-parameter"), format!("매개변수 ID {id}"))))
                    .when(refs.is_empty(), |row| row.child(label(format!("port-source-{key}-empty"), "미지정".to_owned())))
                    .children(refs.iter().enumerate().filter_map(|(index, record)| {
                        Some(label(format!("port-source-{key}-{index}"), record.as_str()?.to_owned()))
                    }))
            }))
            .when(!rows(&port["adoption_evidence"]).is_empty(), |panel| panel.child(adoption_evidence(port)))
            .child(control("port-source-details-close", "출처 상세 닫기", 93)
                .on_click(cx.listener(|view, _, window, cx| view.toggle_port_source_details(window, cx))))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape"
                {
                    view.toggle_port_source_details(window, cx);
                    cx.stop_propagation();
                }
            }))
    }
}

/// @brief 같은 급전의 PCB 채택 위치와 저장 이유를 현재 값에 대조해 표시한다.
fn adoption_evidence(port: &Value) -> Div
{
    div().flex().flex_col().gap_2().child(section_title("PCB 채택 근거"))
        .children(rows(&port["adoption_evidence"]).iter().enumerate().map(|(index, decision)| {
            let state = if decision["matches_current"] == true { "저장 값과 일치" } else { "저장 값과 다름" };
            let basis = match text(&decision["basis"])
            {
                "user_override" => "사용자 입력",
                "missing" => "미정",
                basis => basis,
            };
            let field = text(&decision["field"]);
            let title = if field == "excitation_box" { "급전 영역" } else { field };
            div().flex().flex_col().gap_1()
                .child(label(format!("port-adoption-state-{index}"), format!("{title} · {basis} · {state}")))
                .child(label(format!("port-adoption-field-{index}"), format!("입력 경로 ports.{}.{field}", text(&port["id"]))))
                .child(label(format!("port-adoption-reason-{index}"), format!("채택 이유 · {}", text(&decision["reason"]))))
                .child(label(format!("port-adoption-selection-{index}"), format!("채택 기록 {}", text(&decision["selection_id"]))))
                .when_some(decision["evidence_id"].as_str(), |row, id| {
                    row.child(label(format!("port-adoption-source-{index}"), format!("출처 ID {id}")))
                })
                .when_some(decision["pointer"].as_str(), |row, pointer| {
                    row.child(label(format!("port-adoption-pointer-{index}"), format!("원문 위치 {pointer}")))
                })
        }))
}

fn quantity_value(port: &Value, key: &str) -> String
{
    let Some(value) = field(port, &format!("{key}.value")).as_str().filter(|value| !value.is_empty()) else
    {
        return "미정".to_owned();
    };
    format!("{value} {}", text(field(port, &format!("{key}.unit"))))
}

fn input_status<'a>(port: &'a Value, key: &str) -> &'a str
{
    let raw = text(field(port, &format!("{key}.status")));
    match raw
    {
        "user_entered" => "사용자 입력",
        "source_default" => "출처 기본값",
        "estimated" => "추정",
        "missing" => "미정",
        other => other,
    }
}

impl Workspace
{
    fn toggle_port_source_details(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.port_view
        {
            let details = &mut view.sources;
            details.show_details = !details.show_details;
            if details.show_details
            {
                details.details_heading.focus(window, cx);
                self.scroll.scroll_to_bottom();
            }
            else
            {
                details.details_button.focus(window, cx);
                self.scroll.set_offset(Default::default());
            }
            cx.notify();
        }
    }
}

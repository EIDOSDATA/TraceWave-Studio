//! @brief 저장 목표의 성능 지표, 조건과 평가 상태를 Rust 원본에서 조회한다.

use super::{TargetBandView, field, label, rows, source_status, text};
use gpui::{Div, Role, div, prelude::*, px, rgb};
use serde_json::Value;

pub(super) const METRICS: [(&str, &str); 4] = [
    ("s11_db", "S11"),
    ("radiation_efficiency", "방사 효율"),
    ("total_efficiency", "전체 효율"),
    ("fractional_bandwidth", "비대역폭"),
];

impl TargetBandView
{
    pub(super) fn render_criteria(&self, report: &Value, fields: &Value) -> Div
    {
        let status = &report["input_status"];
        let evaluation = match status["evaluation_status"].as_str()
        {
            Some("not_evaluated") => "성능 평가 · 미평가",
            _ => "성능 평가 상태 · 미정",
        };
        let metrics = div().id("target-criteria-metrics").accessibility_id("target-criteria-metrics")
            .role(Role::Group).aria_label("저장된 성능 기준").flex().flex_wrap().gap_2()
            .children(METRICS.into_iter().map(|(metric, title)| {
                let prefix = format!("criteria.{metric}");
                let mode = text(field(fields, &format!("{prefix}.mode")));
                let unit = text(field(fields, &format!("{prefix}.unit")));
                let operator = text(field(fields, &format!("{prefix}.operator")));
                let limit = text(field(fields, &format!("{prefix}.value")));
                let input = match mode
                {
                    "absent" => "지정 안 함",
                    "missing" => "미정",
                    "value" => "직접 입력",
                    _ => "확인 필요",
                };
                let metric_status = match status["metrics"][metric].as_str()
                {
                    Some("not_evaluated") => "미평가",
                    Some("missing_target") => "한계 미입력",
                    _ => "미정",
                };
                let unit_label = if unit == "1" { "비율".to_owned() } else { format!("단위 {unit}") };
                let limit_status = (mode == "value").then(|| {
                    let value = if unit == "1" { limit.to_owned() } else { format!("{limit} {unit}") };
                    format!("한계 {value} · {}", source_status(text(field(fields, &format!("{prefix}.status")))))
                });
                let sources = rows(field(fields, &format!("{prefix}.source_refs")));
                div().id(format!("target-criteria-{metric}")).accessibility_id(format!("target-criteria-{metric}"))
                    .role(Role::Group).aria_label(title).flex_1().min_w(px(240.)).flex().flex_col().gap_1()
                    .p_2().border_1().border_color(rgb(0xd0d8e3))
                    .child(label(format!("target-criteria-{metric}-name"), title.to_owned()))
                    .child(label(format!("target-criteria-{metric}-mode"), format!("{input} · 조건 {operator} · {unit_label}")))
                    .when_some(limit_status, |card, limit| card.child(label(format!("target-criteria-{metric}-limit"), limit)))
                    .child(label(format!("target-criteria-{metric}-evaluation"), format!("평가 · {metric_status}")))
                    .children(sources.iter().enumerate().filter_map(|(index, source)| {
                        Some(label(format!("target-criteria-{metric}-source-{index}"), source.as_str()?.to_owned()))
                    }))
            }));
        let missing = rows(&status["missing_conditions"]).iter().filter_map(|condition| match condition.as_str()
        {
            Some("port_id") => Some("평가 포트"),
            Some("reference_impedance") => Some("기준 임피던스"),
            Some("reference_plane") => Some("기준면"),
            Some("band.reference") => Some("기준 주파수"),
            _ => None,
        }).collect::<Vec<_>>();
        div().w_full().flex().flex_col().gap_2()
            .child(label("target-criteria-evaluation", evaluation.to_owned()))
            .when(!missing.is_empty(), |panel| panel.child(label("target-criteria-missing", format!("미정 조건 · {}", missing.join(" · ")))))
            .child(metrics)
    }
}

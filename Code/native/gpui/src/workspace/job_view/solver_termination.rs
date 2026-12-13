//! @brief openEMS 작업이 기록한 종료 근거와 해당 입력의 기준을 함께 표시한다.

use gpui::{Div, div, prelude::*};
use serde_json::Value;

use super::label;
use crate::result_view::table_with_spans;

pub(in crate::workspace) fn failure(event: &Value) -> Option<Div>
{
    let termination = event["error"]["details"].get("native_termination")?;
    Some(table("solver-failed-termination", "기준에 도달하지 못한 계산",
        std::slice::from_ref(termination)))
}

pub(super) fn completed(report: &Value) -> Div
{
    let rows = report["runs"].as_array().map_or(&[][..],Vec::as_slice);
    div().flex().flex_col().gap_2()
        .child(table("solver-completed-termination","봉인한 계산 종료 근거",rows))
        .when(report["reused"] == true, |panel| panel.child(label("solver-termination-reused",
            "재후처리에 사용한 원래 계산의 기록입니다.".to_owned())))
}

fn table(id: &'static str, title: &'static str, rows: &[Value]) -> Div
{
    let values = rows.iter().enumerate().map(|(index, row)| {
        let state = match row["state"].as_str()
        {
            Some("end_criterion_reached") => "잔류 에너지 조건 도달",
            Some("energy_threshold_unmet") => "잔류 에너지 조건 미도달",
            _ => "종료 근거 미기록",
        };
        let steps = row["timesteps"].as_u64().zip(row["max_timesteps"].as_u64()).map_or_else(
            || "미기록".to_owned(), |(actual, limit)| format!("{actual}단계 · 최대 {limit}단계"));
        let number = |key| row[key].as_u64().map_or_else(|| "미기록".to_owned(), |value| value.to_string());
        let ratio = row["target_energy_ratio"].as_f64().map_or_else(
            || "미기록".to_owned(), |value| format!("{value:.3e}"));
        let elapsed = row["elapsed_seconds"].as_f64().map_or_else(
            || "미기록".to_owned(), |value| format!("{value:.2} 초"));
        (format!("{id}-{index}"),vec![number("excited_port"),state.to_owned(),steps,ratio,elapsed])
    }).collect();
    div().child(table_with_spans(id,title,&["급전", "종료", "실행 단계와 상한", "잔류 에너지 기준", "실측 시간"],
        &[1, 3, 2, 2, 2],values))
}

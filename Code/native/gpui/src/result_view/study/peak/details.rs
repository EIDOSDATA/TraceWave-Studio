//! @brief 두 직접 표본의 실수와 허수 및 저장한 판정 근거를 함께 표시한다.

use super::super::{array, assessment::pair_cells, metric, status, table_with_spans};
use gpui::{Div, div, prelude::*};
use serde_json::Value;

/// @brief 내부의 영 기준 위치를 사용자에게 보이는 순번으로 옮긴다.
fn ordinal(value: &Value) -> String
{
    value.as_u64().and_then(|n| n.checked_add(1)).map_or_else(|| "미기록".to_owned(), |n| n.to_string())
}

/// @brief 복소 차이 검산을 연구 전체의 수렴 판정과 구별한다.
pub(super) fn render(report: &Value, pair: &Value, proof: &Value) -> Div
{
    let profile = &report["specification"];
    let cells = pair_cells(pair, profile, profile["field_adaptive"].is_object());
    let samples = array(&proof["samples"]);
    let rows = samples.iter().enumerate().map(|(side, point)|
    {
        (format!("study-peak-point-{side}"), vec![ordinal(&point["level"]), ordinal(&point["index"]),
            metric(&point["real"], ""), metric(&point["imag"], "")])
    }).collect();
    let comparison = format!("원문 차이 {} · 저장 차이 {} · 허용값 {}",
        metric(&proof["delta"], ""), cells[1], cells[2]);
    let mut panel = div().min_w_0().w_full().flex().flex_col().gap_1()
        .child(table_with_spans("study-peak-values", "최대 차이 위치의 직접 표본",
            &["수준", "표본 번호", "실수", "허수"], &[2, 3, 6, 6], rows))
        .child(status("study-peak-delta", comparison))
        .child(status("study-peak-verdict", format!("저장 판정 유지 · {}", cells[4])));
    for (side, point) in samples.iter().enumerate()
    {
        let run = point["run"].as_str().unwrap_or("미기록");
        let hash = point["sha256"].as_str().unwrap_or("미기록");
        panel = panel.child(status(format!("study-peak-run-{side}"),
                format!("수준 {} 실행 {run}", ordinal(&point["level"]))))
            .child(status(format!("study-peak-hash-{side}"), format!("자료 SHA-256 {hash}")));
    }
    panel
}

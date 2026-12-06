//! @brief 전체 전력 수지에 저장된 독립 손실 조건과 직접 포트 주파수를 표시한다.

use super::{label, radiation_recording::frequencies, section_title, shown, table_with_spans};
use gpui::{Div, div, prelude::*};
use serde_json::Value;

/// @brief 요청된 전력 수지의 기준값을 같은 조건의 방사 주파수와 함께 읽는다.
pub(super) fn saved(settings: &Value) -> Div
{
    let pane = div().flex().flex_col().gap_2().child(section_title("유전체·도체 독립 손실"));
    let loss = &settings["power_balance"];
    if !loss.is_object()
    {
        return pane.child(label("solver-loss-unset", "저장된 독립 손실 기준이 없습니다.".to_owned()));
    }
    let data = vec![
        ("solver-loss-residual".to_owned(), vec!["최대 상대 잔차".to_owned(), shown(&loss["max_relative_residual"], "")]),
        ("solver-loss-direct-hz".to_owned(), vec!["NF2FF 직접 포트 주파수".to_owned(), frequencies(&settings["radiation"]["frequency_hz"])]),
    ];
    pane.child(table_with_spans("solver-loss-saved", "저장 독립 손실 조건", &["기록 항목", "저장 값"], &[2, 3], data))
}

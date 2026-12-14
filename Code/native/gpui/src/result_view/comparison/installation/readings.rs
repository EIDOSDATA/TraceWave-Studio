//! @brief 양쪽에 실제로 존재하는 관측만 나란히 표시하고 S11이 빠진 주파수의 전력은 유지한다.

use crate::result_view::{array, status, table_with_spans};
use gpui::{Div, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::InstallationComparison;

fn percentage(value: f64) -> String
{
    let percent = value * 100.;
    if !percent.is_finite()
    {
        return format!("비율 {value:.8e}");
    }
    if percent != 0. && !(1e-6..1e7).contains(&percent.abs())
    {
        return format!("{percent:.8e} %");
    }
    format!("{percent:.8} %")
}

/// @brief 반사 계수의 부호와 VSWR 경계 상태를 원문대로 유지한다.
fn sample(row: &Value, key: &str) -> String
{
    let point = &row["s11"];
    if matches!(key, "s11" | "vswr") && point["valid"] != true
    {
        if key == "vswr"
        {
            return "S11 표본 필요".to_owned();
        }
        return row["s11_reason"].as_str().unwrap_or("S11 미기록").to_owned();
    }
    if key == "s11" && let (Some(re), Some(im)) = (point["real"].as_f64(), point["imag"].as_f64())
    {
        if [re, im].iter().any(|value| *value != 0. && value.abs() < 1e-6)
        {
            return format!("{re:.8e} {im:+.8e}j");
        }
        return format!("{re:.8} {im:+.8}j");
    }
    if key == "vswr"
    {
        return match point["vswr_state"].as_str()
        {
            Some("positive_infinity") => "∞ · 완전 반사".to_owned(),
            Some("undefined_active") => "미정 · 반사 크기 1 초과".to_owned(),
            _ => point["vswr"].as_f64().map_or_else(|| "미정".to_owned(), |value| format!("{value:.8}")),
        };
    }
    if key == "total_efficiency" && row["total_efficiency_state"] == "overflow"
    {
        return "표현 범위 초과".to_owned();
    }
    let Some(number) = row[key].as_f64() else
    {
        return "미기록".to_owned();
    };
    if matches!(key, "radiation_efficiency" | "total_efficiency")
    {
        return percentage(number);
    }
    format!("{number:.8e} W·s²")
}

pub(super) fn unavailable(report: &InstallationComparison) -> String
{
    let mut missing = Vec::new();
    for (name, record) in ["A", "B"].iter().zip(&report.observations)
    {
        if array(&record["rows"]).is_empty()
        {
            missing.push(format!("{name} · 방사 관측 미기록"));
        }
    }
    if missing.is_empty()
    {
        return "일치하는 방사 주파수가 없습니다. 방사 좌표에서 두 주파수 목록을 확인하세요.".to_owned();
    }
    missing.join("\n")
}

/// @brief 관측표와 단면에서 같은 기록의 주파수와 위치를 표시한다.
pub(super) fn frequency(report: &InstallationComparison, index: usize) -> String
{
    let hz = report.observations[0]["rows"][report.common[index][0]]["frequency_hz"].as_f64().unwrap_or_default();
    format!("{} · {}번 · 총 {}개", frequency_label(hz), index + 1, report.common.len())
}

pub(super) fn frequency_label(hz: f64) -> String
{
    if hz.fract() == 0.
    {
        format!("{:.9} GHz", hz / 1e9)
    }
    else
    {
        format!("{hz} Hz")
    }
}

pub(super) fn panel(report: &InstallationComparison, index: usize, controls: Div) -> Div
{
    let panel = div().flex().flex_col().gap_2().min_w_0().w_full();
    let Some(indices) = report.common.get(index) else
    {
        return panel.child(status("installation-missing", unavailable(report)).p_2().bg(rgb(0xfff6e6)))
            .child(status("installation-next-action",
                "비교표로 돌아가 같은 주파수에 방사 기록이 있는 완료 해석을 선택하세요.".to_owned()));
    };
    let pair = [0, 1].map(|side| &report.observations[side]["rows"][indices[side]]);
    let title = frequency(report, index);
    let fields = [
        ("s11", "복소 S11"), ("vswr", "VSWR"), ("incident", "입사 전력"), ("reflected", "반사 전력"),
        ("accepted", "수용 전력"), ("radiated", "방사 전력"), ("radiation_efficiency", "방사 효율"),
        ("total_efficiency", "총 효율"),
    ];
    let rows = fields.into_iter().map(|(key, label)|
    {
        (format!("installation-{key}"), vec![label.to_owned(), sample(pair[0], key), sample(pair[1], key)])
    }).collect();
    let review = pair.iter().any(|row| row["power_order_status"] == "requires_review");
    panel.child(controls.child(status("installation-frequency", title).text_color(rgb(0x20344c))))
        .child(table_with_spans("installation-observations", "공통 방사 주파수의 원본별 관측",
            &["항목", "기준 A", "비교 B"], &[2, 4, 4], rows))
        .when(review, |panel| panel.child(status("installation-review",
            "전력 순서 또는 효율을 확인하세요. 원래 값을 표시합니다.".to_owned()).p_2().bg(rgb(0xfff6e6))))
        .child(status("installation-basis",
            "각 실행의 첫 포트 S11 · 반사 전력은 입사 전력과 수용 전력의 차이입니다. 방사 효율은 수용 전력, 총 효율은 입사 전력이 기준입니다.".to_owned()))
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 완전 반사, 크기 1 초과와 미기록을 서로 다른 상태로 표시한다.
    #[test]
    fn distinguishes_missing_active_and_infinite_values_without_clamping_efficiency()
    {
        let mut row = json!({"s11":{"valid":true,"vswr_state":"positive_infinity"}});
        assert!(sample(&row, "vswr").contains('∞'));
        row["s11"]["vswr_state"] = json!("undefined_active");
        assert!(sample(&row, "vswr").contains("1 초과"));
        row["s11"] = Value::Null;
        assert_eq!(sample(&row, "vswr"), "S11 표본 필요");
        assert!(sample(&json!({"s11":{"valid":true,"real":1e-13,"imag":0.}}), "s11").contains("e-13"));
        assert_eq!(percentage(1.25), "125.00000000 %");
        assert_ne!(percentage(1e-14), "0.00000000 %");
    }
}

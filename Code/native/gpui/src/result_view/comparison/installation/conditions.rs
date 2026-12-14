//! @brief 설계 입력의 실제 값과 방사 표본의 기록 위치를 비교하며 미기록은 따로 표시한다.

use crate::result_view::{array, status, table_with_spans};
use gpui::{Div, div, prelude::*};
use serde_json::Value;
use tracewave_core::InstallationComparison;

type Row = (String, Vec<String>);

/// @brief 표시 자릿수가 같아도 실제 값이 다르면 차이를 알린다.
fn row(key: &str, title: &str, values: [&Value; 2], labels: [String; 2]) -> Row
{
    let [a, b] = values;
    let state = if values.iter().any(|value| value.is_null() || (key != "environment" && value.as_array().is_some_and(Vec::is_empty)))
    {
        "미정"
    }
    else if a == b || (key == "center_m" && array(a).len() == 3 && array(b).len() == 3
        && array(a).iter().zip(array(b)).all(|(x, y)| x.as_f64().is_some() && x.as_f64() == y.as_f64()))
    {
        "일치"
    }
    else if labels[0] == labels[1]
    {
        "원본 다름"
    }
    else
    {
        "다름"
    };
    let [left, right] = labels;
    (format!("installation-{key}"), vec![title.to_owned(), left, right, state.to_owned()])
}

fn table(rows: Vec<Row>, caption: &'static str) -> Div
{
    div().w_full().min_w_0().flex().flex_col().gap_2()
        .child(table_with_spans("installation-conditions", caption,
            &["항목", "기준 A", "비교 B", "대조"], &[2, 4, 4, 2], rows))
}

/// @brief 같은 물성을 쓰는 시트가 여러 개여도 전도도와 두께는 조합별로 한 번씩 표시한다.
fn input_label(key: &str, field: &Value) -> String
{
    let mut text = field["display"].as_str().unwrap_or("미기록").to_owned();
    if key == "materials"
    {
        let mut seen = Vec::new();
        for sheet in array(&field["value"])
        {
            if sheet["model"] == "conducting_sheet" && !seen.contains(&sheet)
                && let (Some(sigma), Some(thickness)) = (sheet["conductivity_s_m"].as_f64(), sheet["thickness_m"].as_f64())
            {
                seen.push(sheet);
                let microns = thickness * 1e6;
                let width = if microns < 0.0001
                {
                    format!("{microns:.6e}")
                }
                else
                {
                    format!("{microns:.4}").trim_end_matches('0').trim_end_matches('.').to_owned()
                };
                text.push_str(&format!("\n{} MS·m⁻¹ · {width} µm", sigma / 1e6));
            }
        }
    }
    text
}

/// @brief 동결된 계산 조건을 대조한다.
pub(super) fn inputs(report: &InstallationComparison) -> Div
{
    let fields = [("board", "기판"), ("ports", "급전"), ("materials", "계산 물성"), ("environment", "설치 환경")];
    let rows = fields.into_iter().map(|(key, title)|
    {
        let pair = report.inputs.each_ref().map(|input| &input[key]);
        let values = pair.map(|field| &field["value"]);
        let labels = pair.map(|field| input_label(key, field));
        row(key, title, values, labels)
    }).collect();
    table(rows, "해석에 사용한 설계 입력")
        .child(status("installation-input-scope", "계산에 사용한 조건을 대조합니다. 값이 달라도 각 실행의 기록을 볼 수 있습니다.".to_owned()))
}

/// @brief 긴 각도 목록은 처음과 끝, 표본 수를 남기고 전체 배열로 일치를 판정한다.
pub(super) fn describe(key: &str, value: &Value) -> String
{
    if key == "radius_m" && let Some(radius) = value.as_f64()
    {
        return format!("{radius} m");
    }
    let numbers = array(value).iter().filter_map(Value::as_f64).collect::<Vec<_>>();
    let (Some(first), Some(last)) = (numbers.first(), numbers.last()) else
    {
        return "미기록".to_owned();
    };
    match key
    {
        "center_m" => numbers.iter().zip(["X", "Y", "Z"])
            .map(|(number, axis)| format!("{axis} {:.6} mm", number * 1000.)).collect::<Vec<_>>().join("\n"),
        "frequency_hz" if numbers.len() <= 4 => numbers.iter().map(|number|
            format!("{} GHz", number / 1e9)).collect::<Vec<_>>().join("\n"),
        "frequency_hz" => format!("{}~{} Hz · {}개", first, last, numbers.len()),
        _ => format!("{first}°~{last}° · {}개", numbers.len()),
    }
}

pub(super) fn coordinates(report: &InstallationComparison) -> Div
{
    let fields = [("center_m", "기록 원점"), ("radius_m", "반경"), ("frequency_hz", "방사 주파수"),
        ("theta_deg", "극각 θ"), ("phi_deg", "방위각 φ")];
    let rows = fields.into_iter().map(|(key, title)|
    {
        let pair = report.observations.each_ref().map(|item| &item[key]);
        row(key, title, pair, pair.map(|value| describe(key, value)))
    }).collect();
    let note = if report.same_coordinates.is_some()
    {
        "원점은 각 패턴의 기록 중심입니다. 전체 각도 배열을 대조했습니다."
    }
    else
    {
        "양쪽 모두에 방사 기록이 있어야 원점과 각도 배열을 대조할 수 있습니다."
    };
    table(rows, "방사 자료의 기준 좌표와 관측 목록")
        .child(status("installation-coordinate-scope",
            format!("공통 방사 주파수 {}개 · {note}", report.common.len())))
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 누락된 두 자료와 같은 범위의 다른 각도 표본을 구별한다.
    #[test]
    fn summaries_keep_unknown_and_interior_angle_differences()
    {
        let a = json!([0, 30, 60]);
        let b = json!([0, 31, 60]);
        let labels = [&a, &b].map(|value| describe("theta_deg", value));
        assert_eq!(row("theta_deg", "극각", [&a, &b], labels).1[3], "원본 다름");
        assert_eq!(row("environment", "설치 없음", [&json!([]), &json!([])], Default::default()).1[3], "일치");
        let field = json!({"display":"도전 시트 2개","value":[
            {"model":"conducting_sheet","conductivity_s_m":58e6,"thickness_m":35e-6},
            {"model":"conducting_sheet","conductivity_s_m":58e6,"thickness_m":35e-6}
        ]});
        assert_eq!(input_label("materials", &field), "도전 시트 2개\n58 MS·m⁻¹ · 35 µm");
        assert_eq!(row("empty", "없음", [&json!([]), &json!([])], Default::default()).1[3], "미정");
    }
}

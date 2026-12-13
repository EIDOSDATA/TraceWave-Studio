//! @brief 판정 한계와 봉인한 원래 표본을 보간이나 재판정 없이 표시한다.

use super::{Div, Value, scalar, table_with_spans};

/// @brief 판정 기준이 누락됐거나 연산자가 미확정이면 임의의 부등호를 붙이지 않는다.
pub(super) fn criterion_cells(row: &Value) -> Vec<String>
{
    let coverage = &row["coverage"];
    let counts = format!("가용 {} · 필요 {}", number(&coverage["available"]), number(&coverage["required"]));
    let limit = &row["limit"];
    let threshold = match (row["operator"].as_str(), limit["value"].as_f64())
    {
        (Some("le"), Some(_)) => format!("≤ {}", quantity(&limit["value"], &limit["unit"])),
        (Some("ge"), Some(_)) => format!("≥ {}", quantity(&limit["value"], &limit["unit"])),
        _ => "미정".to_owned(),
    };
    let reason = if limit["status"] == "missing" && !limit["value"].is_number()
    {
        format!("판정 기준 없음 · {}", text(&row["reason"]))
    }
    else
    {
        text(&row["reason"]).to_owned()
    };
    vec![metric(&row["metric"]).to_owned(), threshold, counts, decision(&row["status"]).to_owned(), reason]
}

/// @brief 저장한 판정과 재평가 후보에 동일한 열과 표시 단위를 사용한다.
pub(super) fn criterion_table(title: &'static str, criteria: &[Value]) -> gpui::Stateful<Div>
{
    let rows = criteria.iter().enumerate().map(|(index, row)|
    {
        (format!("target-assessment-criterion-{index}"), criterion_cells(row))
    }).collect();
    table_with_spans("target-assessment-criteria", title, &["지표", "한계", "표본 수", "판정", "이유"],
        &[2, 2, 2, 2, 4], rows)
}

/// @brief 반사계수 0의 음의 무한대와 미기록 표본을 구분한다.
pub(super) fn sample_cells(point: &Value, scale: f64, unit: &str, metric_unit: &Value) -> Vec<String>
{
    let hz = point["frequency_hz"].as_f64().map_or_else(|| "미정".to_owned(), |hz| format!("{} {unit}", scalar(hz / scale)));
    let value = if point["value_state"] == "negative_infinity"
    {
        "−∞ dB".to_owned()
    }
    else
    {
        quantity(&point["value"], metric_unit)
    };
    let reason = point["reason"].as_str().unwrap_or("—").to_owned();
    vec![hz, value, decision(&point["status"]).to_owned(), reason]
}

pub(super) fn frequency_band(report: &Value) -> Option<String>
{
    let low = report["frequency_min_hz"].as_f64()?;
    let high = report["frequency_max_hz"].as_f64()?;
    let (scale, unit) = frequency_unit(&report["frequency_max_hz"]);
    Some(format!("평가 표본 범위 {}–{} {unit}", scalar(low / scale), scalar(high / scale)))
}

pub(super) fn estimated_span(criterion: &Value, scale: f64, unit: &str) -> Option<String>
{
    let estimate = &criterion["sampled_estimate"];
    let low = estimate["low_hz"].as_f64()?;
    let high = estimate["high_hz"].as_f64()?;
    Some(format!("표본에서 추정한 분수 대역폭 {} · {}–{} {unit}",
        quantity(&estimate["value"],&estimate["unit"]),scalar(low / scale),scalar(high / scale)))
}

pub(super) fn text(value: &Value) -> &str
{
    value.as_str().unwrap_or("미정")
}

pub(super) fn number(value: &Value) -> usize
{
    value.as_u64().unwrap_or_default() as usize
}

pub(super) fn decision(value: &Value) -> &str
{
    match value.as_str()
    {
        Some("conditional") => "조건부 표본 통과",
        Some("pass") => "통과",
        Some("fail") => "실패",
        _ => "미평가",
    }
}

pub(super) fn metric(value: &Value) -> &str
{
    match value.as_str()
    {
        Some("s11_db") => "반사 S11",
        Some("radiation_efficiency") => "방사 효율",
        Some("total_efficiency") => "총 효율",
        Some("fractional_bandwidth") => "분수 대역폭",
        _ => text(value),
    }
}

pub(super) fn quantity(value: &Value, unit: &Value) -> String
{
    value.as_f64().map_or_else(|| "미정".to_owned(), |value|
    {
        let (value, unit) = if unit == "1"
        {
            (value * 100.0, "%")
        }
        else
        {
            (value, text(unit))
        };
        let display = scalar(value);
        let short = if display.contains('.') && !display.contains('e')
        {
            display.trim_end_matches('0').trim_end_matches('.')
        }
        else
        {
            &display
        };
        format!("{short} {unit}")
    })
}

pub(super) fn frequency_unit(maximum: &Value) -> (f64, &'static str)
{
    let maximum = maximum.as_f64().unwrap_or_default();
    match maximum
    {
        value if value >= 1e9 => (1e9,"GHz"),
        value if value >= 1e6 => (1e6,"MHz"),
        value if value >= 1e3 => (1e3,"kHz"),
        _ => (1.0,"Hz"),
    }
}

pub(super) fn recorded(value: &Value) -> &str
{
    fn has_value(value: &Value) -> bool
    {
        match value
        {
            Value::Null => false,
            Value::String(value) => !matches!(value.as_str(), "" | "unknown" | "missing"),
            Value::Array(values) => values.iter().any(has_value),
            Value::Object(values) => values.get("value_si").or_else(|| values.get("value"))
                .map_or_else(|| values.values().any(has_value),has_value),
            _ => true,
        }
    }
    if has_value(value)
    {
        return "기록 있음";
    }
    "미정"
}

pub(super) fn verification(value: &Value) -> &str
{
    if value == true
    {
        return "검증됨";
    }
    "검증 미확립"
}

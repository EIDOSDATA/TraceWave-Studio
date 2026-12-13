//! @brief 봉인한 관측의 전력 성분과 효율을 원문 값, 계산 근거 및 표시 상태로 나눈다.

use crate::result_view::{array, power_row};
use serde_json::Value;

type Row = (String, Vec<String>);

/// @brief 포트 파형과 방사 기록에서 읽은 성분을 파생 반사 전력 및 독립 손실과 구별한다.
pub(super) fn component_rows(metrics: &Value, sample: &Value, hz: f64) -> Vec<Row>
{
    let mut rows = Vec::new();
    let mut residuals = Vec::new();
    for row in matching(metrics, hz).filter(|row| power_component(row))
    {
        let (id, mut cells) = display_row(row, sample);
        let basis = match row["key"].as_str()
        {
            Some("incident") => Some("포트 입사파"),
            Some("accepted") => Some("포트 전압·전류"),
            Some("reflected") => Some("파생 · 입사 − 수용"),
            Some("radiated") => Some("NF2FF 기록"),
            Some("residual") => Some("총 전력 수지"),
            _ => None,
        };
        if let Some(basis) = basis
        {
            cells[2] = basis.to_owned();
        }
        if matches!(row["key"].as_str(), Some("residual" | "relative_residual"))
        {
            residuals.push((id, cells));
        }
        else
        {
            rows.push((id, cells));
        }
    }
    if array(&sample["independent_losses"]).is_empty()
    {
        let losses = [("conductor", "도체 독립 손실"), ("dielectric", "유전체 독립 손실")];
        rows.extend(losses.into_iter().map(|(id, title)| (format!("result-power-{id}-loss"),
            vec![title.to_owned(), "—".to_owned(), "독립 흡수 적분".to_owned(), "미기록".to_owned()])));
    }
    rows.extend(residuals);
    rows
}

/// @brief 효율과 지향성은 같은 주파수의 응답에서만 가져오며 공개 분모를 유지한다.
pub(super) fn efficiency_rows(metrics: &Value, sample: &Value, hz: f64) -> Vec<Row>
{
    matching(metrics, hz).filter(|row| !power_component(row)).map(|row| display_row(row, sample)).collect()
}

/// @brief 작은 유효값을 0으로 반올림하지 않고 백분율만 넘친 표본은 원래의 유한한 비를 표시한다.
fn display_row(row: &Value, sample: &Value) -> Row
{
    let (id, mut cells) = power_row(row);
    if row["unit"] == "W*s^2"
    {
        return (id, cells);
    }
    if let Some(number) = row["value"].as_f64()
    {
        if number != 0. && !(1e-6..1e7).contains(&number.abs())
        {
            let unit = row["unit"].as_str().unwrap_or_default();
            cells[1] = format!("{number:.8e} {unit}");
        }
    }
    else if row["unit"] == "%" && row["state"] == "overflow"
        && let Some(key @ ("radiation_efficiency" | "total_efficiency" | "relative_residual")) = row["key"].as_str()
        && let Some(ratio) = sample[key].as_f64().filter(|value| value.is_finite())
    {
        cells[1] = format!("비율 {ratio:.8e}");
        cells[3] = "백분율 범위 초과".to_owned();
    }
    (id, cells)
}

/// @brief 수용 전력 대비 잔차는 단위가 백분율이어도 전력 수지와 나란히 표시한다.
fn power_component(row: &Value) -> bool
{
    row["unit"] == "W*s^2" || row["key"] == "relative_residual"
}

/// @brief 주파수를 반올림하거나 이웃 표본을 보간하지 않고 원래 Hz로 대조한다.
fn matching(metrics: &Value, hz: f64) -> impl Iterator<Item = &Value>
{
    array(&metrics["table_rows"]).iter().filter(move |row| row["frequency_hz"].as_f64() == Some(hz))
}

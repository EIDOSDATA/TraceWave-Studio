//! @brief 표시 반경과 색의 척도를 선택한 방향의 원래 진폭 및 상대 dB와 함께 표시한다.

use super::{FLOOR_DB, mesh::{COLORS, color}, status};
use gpui::{Div, div, prelude::*, px, rgb};
use tracewave_core::{RadiationSample, RadiationSurfacePoint};

/// @brief 총 전계의 기존 접근성 이름을 유지하고 성분 또는 이득을 바꾸면 그 이름도 함께 읽는다.
pub(super) fn chart_scale(name: &str, decibels: bool) -> String
{
    if name == "총 전계"
    {
        return super::super::layout::scale_text(decibels, None);
    }
    format!("{name} · {}", super::scale(decibels))
}

/// @brief 표시 하한으로 잘린 반경에서 값을 역산하지 않고 저장된 관측량을 그대로 읽는다.
pub(super) fn absolute_reading(name: &str, peak: Option<f64>, sample: Option<RadiationSample>) -> Option<String>
{
    let peak = peak?;
    let selected = match sample
    {
        None => "미기록".to_owned(),
        Some(sample) => sample.decibels.map_or_else(|| "−∞ dBi".to_owned(), |db| format!("{db:.8} dBi")),
    };
    Some(format!("{name} 최댓값 {peak:.8} dBi · 선택 {selected}"))
}

/// @brief 절대 이득을 선택해도 무차원 표시 반경과 색은 상대 척도를 유지한다.
pub(super) fn render(record: RadiationSurfacePoint, decibels: bool, name: &str, absolute: Option<String>) -> Div
{
    let [minimum, middle, maximum] = ticks(decibels);
    let scale = super::scale(decibels);
    let reference = if absolute.is_some()
    {
        name
    }
    else
    {
        "총 전계"
    };
    div().min_w_0().flex().flex_col().gap_1()
        .child(status("radiation-surface-scale", format!("반경과 색 · {scale} · {reference} 최댓값 기준")))
        .child(div().flex().items_center().h(px(12.)).children((0..COLORS).map(|index|
        {
            div().flex_1().h_full().bg(color(index))
        })))
        .child(div().flex().items_center().justify_between().gap_2()
            .child(status("radiation-surface-minimum", minimum))
            .child(status("radiation-surface-middle", middle))
            .child(status("radiation-surface-maximum", maximum)))
        .child(status("radiation-surface-radius", reading(record)).text_color(rgb(0x1157b3)))
        .when_some(absolute, |legend, label|
        {
            legend.child(status("radiation-surface-peak", label).text_color(rgb(0x20344c)))
        })
}

/// @brief 각 색 범위의 양 끝과 가운데 값을 표시한다.
pub(super) fn ticks(decibels: bool) -> [String; 3]
{
    if decibels
    {
        return [FLOOR_DB, FLOOR_DB * 0.5, 0.].map(|value| format!("{value:.2} dB"));
    }
    ["0", "0.5", "1"].map(str::to_owned)
}

/// @brief 표시 하한에 닿은 원래 값과 하한 미만으로 잘린 값 및 영점을 구분한다.
pub(super) fn reading(record: RadiationSurfacePoint) -> String
{
    let level = record.relative_db.map_or_else(|| "−∞".to_owned(), |db| format!("{db:.8}"));
    let note = if record.clipped
    {
        " · 표시 하한 미만"
    }
    else
    {
        ""
    };
    format!("선택 반경 {:.8} · 상대 {level} dB{note}", record.radius)
}

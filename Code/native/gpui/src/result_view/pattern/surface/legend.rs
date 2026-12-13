//! @brief 표시 반경과 색의 척도를 선택한 방향의 원래 진폭 및 상대 dB와 함께 표시한다.

use super::{FLOOR_DB, mesh::{COLORS, color}, status};
use gpui::{Div, div, prelude::*, px, rgb};
use tracewave_core::RadiationSurfacePoint;

/// @brief 절대 이득을 선택해도 무차원 표시 반경과 색은 상대 척도를 유지한다.
pub(super) fn render(record: RadiationSurfacePoint, decibels: bool) -> Div
{
    let [minimum, middle, maximum] = ticks(decibels);
    let scale = if decibels
    {
        format!("{FLOOR_DB:.2}~0.00 dB · 총 전계 최댓값 기준")
    }
    else
    {
        "정규화 진폭 0~1".to_owned()
    };
    div().min_w_0().flex().flex_col().gap_1()
        .child(status("radiation-surface-scale", format!("반경과 색 · {scale}")))
        .child(div().flex().items_center().h(px(12.)).children((0..COLORS).map(|index|
        {
            div().flex_1().h_full().bg(color(index))
        })))
        .child(div().flex().items_center().justify_between().gap_2()
            .child(status("radiation-surface-minimum", minimum))
            .child(status("radiation-surface-middle", middle))
            .child(status("radiation-surface-maximum", maximum)))
        .child(status("radiation-surface-radius", reading(record)).text_color(rgb(0x1157b3)))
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

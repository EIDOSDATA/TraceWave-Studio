//! @brief 실행과 성분별 위치를 명시해 서로 다른 Yee 격자의 복소 표본을 혼동하지 않게 한다.

use super::{Value, readings, status};
use gpui::{Div, div, prelude::*, rgb};

fn position(value: &Value) -> String
{
    value.as_f64().map_or_else(|| "미정".to_owned(), |mm| format!("{mm:.8} mm"))
}

fn spectrum(page: &Value) -> String
{
    let point = &page["values_ri"][0][0];
    let (Some(real), Some(imaginary)) = (point[0].as_f64(), point[1].as_f64()) else
    {
        return "유한한 복소 값이 없습니다.".to_owned();
    };
    let unit = match page["unit"].as_str()
    {
        Some("V*s/m") => "V·s·m⁻¹",
        Some("A*s/m") => "A·s·m⁻¹",
        _ => "단위 미정",
    };
    format!("{real:.8e} {imaginary:+.8e}j {unit}")
}

/// @brief 원문 파일은 실행 경로와 별개로 이름과 전체 SHA-256을 함께 표시한다.
pub(super) fn panel(side: &str, label: &str, hz: f64, page: &Value) -> Div
{
    let title = format!("{side} · {label} · {} · 성분별 격자 중앙 표본", readings::frequency_label(hz));
    let file = page["source_ref"]["uri"].as_str().and_then(|uri| uri.rsplit('/').next()).unwrap_or("미정");
    let digest = page["source_ref"]["sha256"].as_str().unwrap_or("미정");
    let coordinates = format!("X {} · Y {} · Z {}", position(&page["u_coordinates_mm"][0]),
        position(&page["v_coordinates_mm"][0]), position(&page["normal_position_mm"]));
    div().flex().flex_col().gap_1().min_w_0().w_full().p_2().bg(rgb(0xf4f7fb))
        .child(status("installation-field-sample", title).text_color(rgb(0x20344c)))
        .child(status("installation-field-value", spectrum(page)))
        .child(status("installation-field-position", coordinates).text_xs())
        .child(status("installation-field-file", format!("원본 {file} · SHA-256")).text_xs())
        .child(status("installation-field-hash", digest.to_owned()).text_xs())
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 음의 허수와 작은 전기장, 영인 자기장, 유한하지 않은 원문을 다르게 표시한다.
    #[test]
    fn preserves_complex_units_and_unknown_values()
    {
        let mut page = json!({"unit":"V*s/m","values_ri":[[[1e-18,-3.0]]]});
        assert_eq!(spectrum(&page), "1.00000000e-18 -3.00000000e0j V·s·m⁻¹");
        page = json!({"unit":"A*s/m","values_ri":[[[0.,0.]]]});
        assert_eq!(spectrum(&page), "0.00000000e0 +0.00000000e0j A·s·m⁻¹");
        page["values_ri"][0][0] = Value::Null;
        assert_eq!(spectrum(&page), "유한한 복소 값이 없습니다.");
    }
}

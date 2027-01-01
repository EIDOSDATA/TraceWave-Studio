//! @brief 현재 연 적층의 표기와 공칭 두께를 발행 원문 및 검색 초점과 구분한다.

use super::label;
use gpui::{Div, div, prelude::*, rgb};
use serde_json::Value;

/// @brief 발행 표의 알려진 두께 설명만 번역하고 모델명과 수량, 단위, 공차를 그대로 둔다.
pub(super) fn display(name: &str) -> String
{
    name.replace("(Special/Finished thickness", " (특수 · 완성 두께 ")
        .replace("(特殊/成品板厚", " (특수 · 완성 두께 ")
        .replace("(通用/成品板厚", " (일반 · 완성 두께 ")
        .replace("(成品板厚", " (완성 두께 ")
        .replace("（成品板厚", " (완성 두께 ")
}

/// @brief 발행 표기에 쓰인 두께로 누락된 공칭값을 추정하지 않는다.
fn properties(item: &Value) -> String
{
    let publisher = item["publisher"].as_str().unwrap_or("업체 미기록");
    let layers = item["layer_count"].as_u64().map_or_else(|| "층수 미정".to_owned(), |value| format!("{value}층"));
    let nominal = item["nominal_thickness_mm"].as_f64()
        .map_or_else(|| "공칭 두께 미정".to_owned(), |value| format!("공칭 두께 {value} mm"));
    format!("{publisher} · {layers} · {nominal}")
}

/// @brief 왼쪽 선택 행이 화면 밖으로 이동해도 열린 원문과 같은 자료를 명시한다.
pub(super) fn summary(item: &Value) -> Div
{
    let name = display(item["label"].as_str().unwrap_or("이름 미기록"));
    div().flex().flex_col().gap_1().p_2().bg(rgb(0xe8eff7)).text_color(rgb(0x20344c))
        .child(label("catalog-stack-name", name))
        .child(div().flex().flex_wrap().gap_2()
            .child(label("catalog-stack-properties", properties(item)).text_size(gpui::rems(13. / 16.)))
            .child(label("catalog-publisher-note", "발행 업체와 소재 제조사는 다를 수 있습니다.".into())
                .text_size(gpui::rems(13. / 16.))))
}

#[cfg(test)]
mod tests
{
    use super::{display, properties};
    use serde_json::json;

    /// @brief 식별자 안의 기호와 자료가 지정한 소수 자릿수를 보존한다.
    #[test]
    fn format_only_known_thickness_descriptions()
    {
        assert_eq!(display("A/B(Special/Finished thickness0.60±0.10mm)"), "A/B (특수 · 완성 두께 0.60±0.10mm)");
        assert_eq!(display("시료(通用/成品板厚0.8±0.10mm)"), "시료 (일반 · 완성 두께 0.8±0.10mm)");
        assert_eq!(display("ABC-1/2"), "ABC-1/2");
    }

    /// @brief 이름에 적힌 완성 두께와 별도로 기록된 공칭 두께의 차이를 숨기지 않는다.
    #[test]
    fn nominal_value_is_independent_of_label()
    {
        let mut item = json!({"label":"시료(成品板厚0.81±0.10mm)", "publisher":"JLCPCB", "layer_count":4});
        assert_eq!(properties(&item), "JLCPCB · 4층 · 공칭 두께 미정");
        item["nominal_thickness_mm"] = json!(0.8);
        assert_eq!(properties(&item), "JLCPCB · 4층 · 공칭 두께 0.8 mm");
        assert_eq!(item["label"], "시료(成品板厚0.81±0.10mm)");
    }
}

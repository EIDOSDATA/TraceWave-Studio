//! @brief 출처 수량에 붙은 코어의 상태 구분자만 화면에 맞추고 원본과 사용자 값은 보존한다.

use gpui::prelude::*;
use super::{Div, Value, div, rgb, text};

/// @brief 숫자와 단위에 이어지는 값 상태만 바꾼다. 단위와 수식 안의 빗금은 보존한다.
fn parts(raw: &str) -> Option<(&str, &str)>
{
    if let Some((amount, state)) = raw.rsplit_once(" / ")
        && matches!(state, "직접 입력" | "자료 기본값" | "추정값" | "미정" | "해당 없음" | "미지원" | "값 충돌")
        && amount.split_whitespace().next().is_some_and(|part| part.parse::<f64>().is_ok_and(f64::is_finite))
    {
        return Some((amount, state));
    }
    None
}

/// @brief 표의 접근성 이름과 가정 탭에서 읽을 수량과 상태를 조합한다.
pub(super) fn quantity(value: &Value) -> String
{
    let raw = text(value);
    parts(raw).map_or_else(|| raw.to_owned(), |(amount, state)| format!("{amount} · {state}"))
}

/// @brief 좁은 화면에서는 상태 전체를 다음 줄로 내려 긴 수치 뒤에 한 글자만 남지 않게 한다.
pub(super) fn cell(value: &Value) -> Div
{
    let raw = text(value);
    let Some((amount, state)) = parts(raw) else
    {
        return div().min_w_0().child(raw.to_owned());
    };
    div().min_w_0().flex().flex_wrap().gap_1().items_center()
        .child(div().min_w_0().child(amount.to_owned()))
        .child(div().px_1().bg(rgb(0xeaf0f6)).text_color(rgb(0x425970)).child(state.to_owned()))
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 양과 상태를 분리해 읽어도 복사할 원문과 정밀도는 달라지지 않는다.
    #[test]
    fn quantity_status_is_only_reformatted_for_display()
    {
        let raw = json!("1.2700 mm / 자료 기본값");
        assert_eq!(quantity(&raw), "1.2700 mm · 자료 기본값");
        assert_eq!(raw, "1.2700 mm / 자료 기본값");
        assert_eq!(quantity(&json!("1e-6 S/m / 직접 입력")), "1e-6 S/m · 직접 입력");
        for source in ["문서 / 직접 입력", "x / y", "15 mm / 사용자 원문", "미정"]
        {
            assert_eq!(quantity(&json!(source)), source);
        }
    }
}

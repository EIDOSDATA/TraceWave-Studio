//! @brief 선택한 결과의 주파수를 현재 저장 급전의 양 끝값과 대조한다.

use super::{Value, quantity_value};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Position
{
    Below,
    Inside,
    Above,
    Unknown,
}

/// @brief 표시용 단위와 반올림을 배제하고 코어가 해석한 Hz 수치로 양 끝을 포함해 비교한다.
pub(super) fn position(port: &Value, hz: f64) -> Position
{
    let band = &port["validity_hz"];
    let (Some(low), Some(high)) = (band["min"].as_f64(), band["max"].as_f64()) else
    {
        return Position::Unknown;
    };
    if !hz.is_finite() || hz < 0.0 || low <= 0.0 || high <= low
    {
        return Position::Unknown;
    }
    if hz < low
    {
        return Position::Below;
    }
    if hz > high
    {
        return Position::Above;
    }
    Position::Inside
}

impl Position
{
    /// @brief 과거 결과 자체의 합격 여부와 구별하도록 비교 기준을 항상 함께 읽는다.
    pub(super) fn label(self) -> &'static str
    {
        match self
        {
            Self::Below | Self::Above => "현재 저장 급전 · 유효 대역 밖",
            Self::Inside => "현재 저장 급전 · 유효 대역 안",
            Self::Unknown => "현재 저장 급전 · 유효 대역 미정",
        }
    }

    /// @brief 직접 입력과 매개변수의 표시 단위를 유지하고 누락된 쪽도 명시한다.
    pub(super) fn description(self, port: &Value) -> String
    {
        let lower = quantity_value(port, "validity_hz.min");
        let upper = quantity_value(port, "validity_hz.max");
        let label = self.label();
        let reason = match self
        {
            Self::Below => " · 하한 미만",
            Self::Above => " · 상한 초과",
            Self::Inside => "",
            Self::Unknown => return format!("{label} · 하한 {lower} · 상한 {upper}"),
        };
        format!("{label}{reason} · {lower} ~ {upper}")
    }
}

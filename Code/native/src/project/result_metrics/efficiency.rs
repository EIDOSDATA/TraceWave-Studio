//! @brief 전력 표와 목표 평가에서 같은 원본 입사 전력 기준의 총 효율을 계산한다.

/// @brief 원래 0인 방사 전력과 양수 비율이 표현 범위를 벗어나 0으로 반올림된 경우를 구분한다.
pub(in crate::project) fn total(radiated: f64, incident: f64) -> Option<f64>
{
    if !radiated.is_finite() || !incident.is_finite() || incident <= 0.0
    {
        return None;
    }
    let fraction = radiated / incident;
    if !fraction.is_finite() || (fraction == 0.0 && radiated != 0.0)
    {
        return None;
    }
    Some(fraction)
}

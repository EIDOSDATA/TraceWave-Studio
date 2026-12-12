//! @brief 대칭 도체의 절반만 차분해 양면 총전류와 면적당 줄 손실을 독립 적분한다.

use super::{CONDUCTIVITY, PERMEABILITY};
use rustfft::num_complex::Complex64;
use std::f64::consts::TAU;

/// @brief 표면 전계와 양면 총전류의 비, 총전류 진폭 제곱당 시간 평균 손실이다.
pub(super) struct Integral
{
    pub(super) impedance_ohm: Complex64,
    pub(super) loss_per_current_squared: f64,
}

/// @brief 균질 등방 도체의 전계 확산 방정식을 두께 중앙에서 한쪽 표면까지 푼다.
/// @param intervals 도체 전체 두께의 균등 구간 수로, 반쪽에도 짝수 개의 구간을 둔다.
/// @details exp(+jωt)에서 변위 전류를 무시하면 E'' = jωμσE이다. 대칭면에서 E' = 0이므로
/// 첫 전진 차는 중앙 2차 차분의 절반이다. 중앙 전계를 1로 잡은 배율은 마지막 비에서 소거된다.
/// 합성 Simpson 적분에서 양면 계수 2와 시간 평균 전력의 계수 1/2가 손실 항에서 상쇄된다.
pub(super) fn integrate(frequency_hz: f64, thickness_m: f64, intervals: usize) -> Integral
{
    assert!(intervals >= 4 && intervals.is_multiple_of(4));
    let half = intervals / 2;
    let step = thickness_m / intervals as f64;
    let curvature = Complex64::new(0.0, TAU * frequency_hz * PERMEABILITY * CONDUCTIVITY * step * step);
    let mut field = Complex64::new(1.0, 0.0);
    let mut increment = curvature * 0.5;
    let mut field_sum = field;
    let mut intensity_sum = field.norm_sqr();
    for index in 1..=half
    {
        field += increment;
        increment += curvature * field;
        let weight = match index
        {
            last if last == half => 1.0,
            even if even.is_multiple_of(2) => 2.0,
            _ => 4.0,
        };
        field_sum += field * weight;
        intensity_sum += field.norm_sqr() * weight;
    }

    let scale = CONDUCTIVITY * step / 3.0;
    let total_current = field_sum * (2.0 * scale);
    let mean_loss = intensity_sum * scale;
    Integral
    {
        impedance_ohm: field / total_current,
        loss_per_current_squared: mean_loss / total_current.norm_sqr(),
    }
}

//! @brief 선택한 복소 S 채널의 실제 인접 표본에서 위상 변화율과 군지연을 구한다.

use super::{NetworkPage, Pair, finite_state, phase};
use std::f64::consts::{PI, TAU};

#[cfg(test)]
mod tests;

impl NetworkPage
{
    /// @brief 페이지 경계와 관계없이 원본의 이웃을 사용하고 부호 규약과 미정 상태를 구분한다.
    pub(super) fn group_delay(&self, index: usize, row: usize, column: usize) -> (Option<f64>, &'static str)
    {
        if !self.is_s()
        {
            return (None, "not_applicable");
        }
        let sign = match self.phasor_convention.as_str()
        {
            "exp(+j*omega*t)" => -1.0,
            "exp(-j*omega*t)" => 1.0,
            _ => return (None, "unknown_phasor"),
        };
        let sample = |position|
        {
            let value = self.value(position, row, column)?;
            Some((value, phase(value)?))
        };
        let Some(center) = sample(index) else
        {
            return (None, "phase_unavailable");
        };
        let mut slopes = Vec::with_capacity(2);
        let next = (index + 1 < self.frequency_hz.len()).then_some(index + 1);
        for neighbor in [index.checked_sub(1), next].into_iter().flatten()
        {
            let Some(nearby) = sample(neighbor) else
            {
                return (None, "phase_unavailable");
            };
            let delta = phase_step(center, nearby);
            if (delta.abs() - PI).abs() <= 1e-10
            {
                return (None, "ambiguous_phase_step");
            }
            let width = self.frequency_hz[neighbor] - self.frequency_hz[index];
            slopes.push((width.abs(), delta / width));
        }
        let estimate = match slopes.as_slice()
        {
            [(_, slope)] => *slope,
            [(left, first), (right, second)] => first * (right / (left + right)) + second * (left / (left + right)),
            _ => return (None, "insufficient_samples"),
        };
        finite_state(sign * estimate * (1e9 / TAU), "finite")
    }
}

/// @brief π를 더하고 빼며 유효 자릿수의 절반 이상을 잃기 쉬운 미소 각도에서만 켤레곱을 쓴다.
fn phase_step((center, angle): (Pair, f64), (nearby, next): (Pair, f64)) -> f64
{
    let delta = (next - angle + PI).rem_euclid(TAU) - PI;
    if delta.abs() > f64::EPSILON.sqrt()
    {
        return delta;
    }
    let [a, b] = scaled(center);
    let [c, d] = scaled(nearby);
    let cross = a * d - b * c;
    let dot = a * c + b * d;
    if cross == 0.0
    {
        return delta;
    }
    cross.atan2(dot)
}

/// @brief 영점이 아닌 각 복소 표본을 따로 정규화해 곱의 오버플로와 언더플로를 피한다.
fn scaled([real, imaginary]: Pair) -> Pair
{
    let maximum = real.abs().max(imaginary.abs());
    [real / maximum, imaginary / maximum]
}

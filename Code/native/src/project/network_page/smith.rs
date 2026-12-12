//! @brief 원본 S 대각 채널의 Smith 정합 구동점과 단위별 수치 상태를 계산한다.

#[cfg(test)]
mod tests;

use super::{NetworkPage, Pair, pair_magnitude};
use crate::{Error, Result};
use serde_json::{Value, json};

type SmithValue = (Option<Pair>, &'static str);

impl NetworkPage
{
    /// @brief 선택한 대각 채널의 저장 표본만 읽어 두 격자에서 같은 반사계수와 정합 조건을 반환한다.
    pub(in crate::project) fn smith(&self, port: usize, chart: &str, offset: usize, limit: usize) -> Result<Value>
    {
        if !self.is_s()
        {
            return Err(Error::Unsupported("Smith 표시는 S 대각 채널을 사용합니다."));
        }
        if port >= self.port_ids.len() || !matches!(chart, "impedance" | "admittance")
        {
            return Err(Error::Schema("Smith 포트 또는 표시 종류가 유효하지 않습니다."));
        }
        let total = self.frequency_hz.len();
        if offset >= total || !(1..=201).contains(&limit)
        {
            return Err(Error::Resource("Smith 표본은 유효한 시작 순번과 1~201개 크기가 필요합니다."));
        }
        let mut reasons = Vec::new();
        for (missing, reason) in [
            (self.wave_definition == "unknown", "wave_definition_unknown"),
            (self.phasor_convention == "unknown", "phasor_convention_unknown"),
            (self.port_modes.iter().any(|mode| mode != "single_ended"), "port_mode_unsupported"),
            (self.current_orientation.iter().any(|value| value != "into_dut"), "current_orientation_unknown"),
        ]
        {
            if missing
            {
                reasons.push(reason);
            }
        }
        let end = (offset + limit).min(total);
        let points: Vec<_> = (offset..end).map(|index| self.smith_point(index, port, reasons.clone())).collect();
        Ok(json!({"chart":chart,"channel":{"row":port,"column":port},"points":points,"offset":offset,"total":total,
            "next_offset":(end < total).then_some(end),"termination":"other_ports_matched_to_their_recorded_z0",
            "impedance_meaning":"driving_point_input_not_z_matrix_diagonal","physics_validated":false}))
    }

    /// @brief 해당 주파수의 모든 포트 기준을 확인한 뒤 구동점 임피던스와 어드미턴스를 계산한다.
    fn smith_point(&self, index: usize, port: usize, mut reasons: Vec<&'static str>) -> Value
    {
        let references = self.z0_ohm.as_ref().map(|rows| &rows[index]);
        if references.is_none_or(|values| values.iter().any(|value| value.is_none_or(|[real, imag]| real <= 0.0 || imag != 0.0)))
        {
            reasons.push("real_positive_z0_required");
        }
        let reference = references.and_then(|values| values[port]);
        let valid = self.valid_mask[index][port][port];
        if !valid
        {
            reasons.push("masked_sample");
        }
        let gamma = self.values_ri[index][port][port];
        let mut point = json!({"index":index,"frequency_hz":self.frequency_hz[index],"gamma_ri":gamma,"z0_ohm":reference,
            "normalized_impedance_ri":null,"normalized_admittance_ri":null,"input_impedance_ohm_ri":null,"input_admittance_siemens_ri":null,
            "impedance_state":"unavailable","admittance_state":"unavailable","normalized_impedance_state":"unavailable",
            "normalized_admittance_state":"unavailable","passivity_region":"unknown","status":self.sample_status[index][port][port],
            "origin":self.sample_origin[index],"smith_valid":reasons.is_empty(),"projection_status":"unavailable"});
        if reasons.is_empty() && let (Some([real, imag]), Some([resistance, _])) = (gamma, reference)
        {
            point["passivity_region"] = json!(region(pair_magnitude([real, imag])));
            let plus = [1.0 + real, imag];
            let minus = [1.0 - real, -imag];
            let (normalized_z, z) = smith_pair(plus, minus, |value| value * resistance);
            let (normalized_y, y) = smith_pair(minus, plus, |value| value / resistance);
            for (name, field, (value, state)) in [
                ("normalized_impedance_state", "normalized_impedance_ri", normalized_z),
                ("normalized_admittance_state", "normalized_admittance_ri", normalized_y),
                ("impedance_state", "input_impedance_ohm_ri", z),
                ("admittance_state", "input_admittance_siemens_ri", y),
            ]
            {
                point[name] = json!(state);
                point[field] = json!(value);
            }
            point["projection_status"] = json!("valid");
            if [normalized_z, normalized_y, z, y].iter().any(|(_, state)| *state == "nonfinite")
            {
                point["projection_status"] = json!("nonfinite_projection");
                reasons.push("nonfinite_projection");
            }
        }
        point["reasons"] = json!(reasons);
        point
    }
}

/// @brief VSWR과 같은 크기를 사용해 단위원 위와 양쪽의 표본을 구분한다.
fn region(magnitude: f64) -> &'static str
{
    if magnitude > 1.0
    {
        return "active_region";
    }
    if magnitude == 1.0
    {
        return "unit_circle";
    }
    "inside_unit_circle"
}

/// @brief 두 성분이 모두 표시 가능한 복소 수량만 반환한다.
fn finite(pair: Pair) -> SmithValue
{
    if pair.iter().all(|value| value.is_finite())
    {
        return (Some(pair), "finite");
    }
    (None, "nonfinite")
}

/// @brief 분모가 정확히 0인 극점과 정규값 또는 실제 단위의 범위 초과를 구분한다.
fn smith_pair(numerator: Pair, denominator: Pair, dimensional: impl Fn(f64) -> f64) -> (SmithValue, SmithValue)
{
    let scale = denominator[0].abs().max(denominator[1].abs());
    if scale == 0.0
    {
        return ((None, "infinite"), (None, "infinite"));
    }
    if denominator[0] == 0.0
    {
        return imaginary_divisor(numerator, denominator[1], dimensional);
    }
    let [a, b] = numerator.map(|value| value / scale);
    let [c, d] = denominator.map(|value| value / scale);
    let magnitude = c * c + d * d;
    let c = c / magnitude;
    let d = d / magnitude;
    let normalized = [a * c + b * d, b * c - a * d];
    (finite(normalized), finite(normalized.map(dimensional)))
}

/// @brief 순허수 분모에서는 실수부와 허수부를 따로 나눈다.
/// @details 정규값의 범위를 넘는 성분은 분자에 기준 저항을 먼저 적용해 유한한 실제 단위를 복구한다.
fn imaginary_divisor([real, imag]: Pair, divisor: f64, dimensional: impl Fn(f64) -> f64) -> (SmithValue, SmithValue)
{
    let rotated = [imag, -real];
    let normalized = rotated.map(|value| value / divisor);
    let converted = std::array::from_fn(|index|
    {
        if normalized[index].is_finite()
        {
            return dimensional(normalized[index]);
        }
        dimensional(rotated[index]) / divisor
    });
    (finite(normalized), finite(converted))
}

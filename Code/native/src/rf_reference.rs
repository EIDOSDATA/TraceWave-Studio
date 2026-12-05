//! @brief 이상 반파장 도선과 양면 대칭 평면 도체의 독립 기준 계산이다.

use std::f64::consts::PI;

use rustfft::num_complex::Complex64;
use serde_json::{Value, json};

use crate::{Error, Result};

pub(crate) const DIPOLE_DIRECTIVITY: f64 = 1.6409;
pub(crate) const MAXIMUM_PATTERN_ERROR: f64 = 0.15;
pub(crate) const RELATIVE_DIRECTIVITY_ERROR: f64 = 0.1;
pub(crate) const EFFICIENCY_ERROR: f64 = 0.15;
pub(crate) const DIPOLE_SOURCE: &str = "https://radiance.ece.utoronto.ca/ece422/notes/07-halfwave.pdf";
pub(crate) const SHEET_SOURCE: &str = "https://fab.cba.mit.edu/classes/862.25/notes/circuits.pdf";

/// @brief 로컬 검증 명령이 지정한 기준식의 입력과 보고서 형식을 연결한다.
pub fn evaluate_rf_reference(kind: &str, input: &Value) -> Result<Value>
{
    match kind
    {
        "halfwave-pattern" => Ok(json!(halfwave_power_pattern(&input["theta_deg"])?)),
        "dipole-assessment" =>
            assess_dipole(&input["theta_deg"], &input["normalized_power"], &input["metrics"]),
        "symmetric-sheet" => sheet_reference(input),
        "pec-dipole-preparation" => crate::solver::prepare_reference_dipole(input),
        _ => Err(Error::Unsupported("독립 RF 기준식 종류가 유효하지 않습니다.")),
    }
}

/// @brief JSON의 유한 수를 그대로 읽고 논리값과 미정값을 거절한다.
fn finite_number(value: &Value) -> Option<f64>
{
    value.as_f64().filter(|number| number.is_finite())
}

/// @brief 물리량에 필요한 유한 양수의 범위를 확인한다.
fn positive_number(value: &Value) -> Option<f64>
{
    finite_number(value).filter(|number| *number > 0.0)
}

/// @brief 자유공간에서 이상 반파장 정현파 전류 도선의 정규화 전력 패턴을 구한다.
/// @details 두 축에는 해석적 극한 0을 쓰고 대칭 정현파 항으로 소각도 상쇄를 줄인다.
fn halfwave_power_pattern(theta_deg: &Value) -> Result<Vec<f64>>
{
    const INVALID_THETA: Error =
        Error::Schema("반파장 참조에는 0~180 degree의 유한 theta 목록이 필요합니다.");
    let angles = theta_deg.as_array().filter(|angles| (1..=361).contains(&angles.len()))
        .ok_or(INVALID_THETA)?;
    angles.iter().map(|value|
    {
        let theta = finite_number(value).filter(|theta| (0.0..=180.0).contains(theta))
            .ok_or(INVALID_THETA)?;
        let angle = theta.min(180.0 - theta).to_radians();
        if angle == 0.0
        {
            return Ok(0.0);
        }
        let amplitude = (PI * (angle / 2.0).sin().powi(2)).sin() / angle.sin();
        Ok(amplitude * amplitude)
    }).collect()
}

/// @brief 첫 방위각 절단면의 기존 판정과 전체 절단면 관찰값을 보고한다.
pub(crate) fn assess_dipole(theta_deg: &Value, normalized_power: &Value, metrics: &Value) -> Result<Value>
{
    let expected = halfwave_power_pattern(theta_deg)?;
    let rows = normalized_power.as_array().filter(|rows| rows.len() == expected.len())
        .ok_or(Error::Schema("독립 패턴 비교의 theta/phi 행렬이 유효하지 않습니다."))?;
    let width = rows[0].as_array().map(Vec::len).filter(|width| (1..=360).contains(width))
        .ok_or(Error::Schema("독립 패턴 비교의 theta/phi 행렬이 유효하지 않습니다."))?;
    const INVALID_POWER: Error =
        Error::Schema("독립 패턴 비교에는 유한 정규화 전력 행렬이 필요합니다.");
    let mut maximum_pattern_error: f64 = 0.0;
    let mut maximum_pattern_error_all_phi: f64 = 0.0;
    for (row, ideal) in rows.iter().zip(&expected)
    {
        let row = row.as_array().filter(|row| row.len() == width).ok_or(INVALID_POWER)?;
        let errors = row.iter().map(|value| -> Result<f64>
        {
            let power = finite_number(value).filter(|power| (0.0..=1.0 + 1e-12).contains(power))
                .ok_or(INVALID_POWER)?;
            Ok((power - ideal).abs())
        });
        for (index, error) in errors.enumerate()
        {
            let error = error?;
            if index == 0
            {
                maximum_pattern_error = maximum_pattern_error.max(error);
            }
            maximum_pattern_error_all_phi = maximum_pattern_error_all_phi.max(error);
        }
    }
    const INVALID_METRICS: Error = Error::Schema("독립 참조 비교에 실제 지향성과 방사 효율이 필요합니다.");
    let directivity = positive_number(&metrics["directivity_linear"]).ok_or(INVALID_METRICS)?;
    let measured_efficiency = &metrics["radiation_efficiency"];
    let efficiency = positive_number(measured_efficiency).ok_or(INVALID_METRICS)?;
    let relative_directivity_error = (directivity / DIPOLE_DIRECTIVITY - 1.0).abs();
    let efficiency_error = (efficiency - 1.0).abs();
    let passed = maximum_pattern_error <= MAXIMUM_PATTERN_ERROR
        && relative_directivity_error <= RELATIVE_DIRECTIVITY_ERROR && efficiency_error <= EFFICIENCY_ERROR;
    let status = if passed { "passed" } else { "requires_review" };
    let reported_efficiency_error = measured_efficiency.as_u64()
        .map_or_else(|| json!(efficiency_error), |value| json!(value - 1));
    Ok(json!({
        "schema": "rfad.dipole-independent-assessment/0.1",
        "status": status,
        "passed": passed,
        "maximum_pattern_error": maximum_pattern_error,
        "relative_directivity_error": relative_directivity_error,
        "efficiency_error": reported_efficiency_error,
        "acceptance": {
            "maximum_pattern_error": MAXIMUM_PATTERN_ERROR,
            "relative_directivity_error": RELATIVE_DIRECTIVITY_ERROR,
            "efficiency_error": EFFICIENCY_ERROR
        },
        "pattern_comparison_phi_index": 0,
        "maximum_pattern_error_all_phi": maximum_pattern_error_all_phi,
        "reference_directivity": DIPOLE_DIRECTIVITY,
        "ideal_normalized_power": expected,
        "reference_source": DIPOLE_SOURCE,
        "reference_scope": "finite_radius_discretized_dipole_vs_ideal_thin_half_wave_preliminary_reference",
        "formal_convergence": "not_established",
        "physics_validated": false,
        "manufacturing_validated": false,
        "measurement_validated": false
    }))
}

/// @brief 균질 도체의 양쪽 경계에 대칭 여기를 둔 확산식의 깊이와 복소 임피던스를 구한다.
/// @details exp(+j*omega*t)와 총 표면 전류를 쓰고 변위 전류 및 거칠기를 생략한 모델이다.
fn symmetric_sheet_impedance(frequency: f64, conductivity: f64, thickness: f64,
    permeability: f64) -> Result<(f64, Complex64)>
{
    const OUTSIDE_RANGE: Error = Error::Resource("평면 도체 참조식의 유한 수치 범위를 벗어났습니다.");
    let omega = 2.0 * PI * frequency;
    let depth = (2.0 / (omega * permeability * conductivity)).sqrt();
    if !depth.is_finite() || depth <= 0.0
    {
        return Err(OUTSIDE_RANGE);
    }

    let one = Complex64::new(1.0, 0.0);
    let gamma = Complex64::new(1.0, 1.0) / depth;
    let argument = gamma * thickness / 2.0;
    let impedance;
    if argument.norm() < 1e-4
    {
        // 얇은 도체의 작은 유도 성분을 유지하도록 z*coth(z)의 급수를 쓴다.
        let squared = argument * argument;
        impedance = (one + squared / 3.0 - squared * squared / 45.0
            + 2.0 * squared * squared * squared / 945.0) / (conductivity * thickness);
    }
    else
    {
        let coth = if argument.re > 350.0
        {
            one
        }
        else
        {
            let decay = (-2.0 * argument).exp();
            (one + decay) / (one - decay)
        };
        impedance = gamma * coth / (2.0 * conductivity);
    }
    if !impedance.re.is_finite() || !impedance.im.is_finite() || impedance.re <= 0.0
    {
        return Err(OUTSIDE_RANGE);
    }
    Ok((depth, impedance))
}

/// @brief 대칭 도체식의 입력 물리량과 적용 가정을 함께 기록한다.
pub(crate) fn sheet_reference(input: &Value) -> Result<Value>
{
    const INVALID_INPUT: Error =
        Error::Schema("평면 도체식에는 주파수/전도도/두께/투자율의 명시적 양수가 필요합니다.");
    let frequency = positive_number(&input["frequency_hz"]).ok_or(INVALID_INPUT)?;
    let conductivity = positive_number(&input["conductivity_s_per_m"]).ok_or(INVALID_INPUT)?;
    let thickness = positive_number(&input["thickness_m"]).ok_or(INVALID_INPUT)?;
    let permeability = positive_number(&input["permeability_h_per_m"]).ok_or(INVALID_INPUT)?;
    let (depth, impedance) = symmetric_sheet_impedance(frequency, conductivity, thickness, permeability)?;
    Ok(json!({
        "schema": "rfad.symmetric-sheet-reference/0.1",
        "frequency_hz": input["frequency_hz"],
        "conductivity_s_per_m": input["conductivity_s_per_m"],
        "thickness_m": input["thickness_m"],
        "permeability_h_per_m": input["permeability_h_per_m"],
        "skin_depth_m": depth,
        "sheet_impedance_ohm": [impedance.re, impedance.im],
        "phasor_convention": "exp(+j*omega*t)",
        "current_definition": "total_peak_surface_current_density_A_per_m",
        "power_density_formula": "0.5*Re(Z_sheet)*abs(K_peak)^2",
        "assumptions": ["homogeneous_isotropic_linear_planar_slab", "good_conductor_displacement_current_neglected",
            "symmetric_two_sided_excitation", "no_roughness_or_contact_model"],
        "reference_source": SHEET_SOURCE,
        "derivation": "Maxwell_diffusion_equation_with_symmetric_slab_boundary_not_direct_source_quote",
        "applicability": "requires_explicit_excitation_and_boundary_validation",
        "native_executed": false,
        "physics_validated": false,
        "measurement_validated": false
    }))
}

#[cfg(test)]
mod tests;

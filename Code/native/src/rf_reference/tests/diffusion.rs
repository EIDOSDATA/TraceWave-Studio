//! @brief 검증 441의 대칭 도체 기준식에 독립 확산 차분과 줄 손실 적분을 적용한다.
//! @details 계약 08의 7.2절에 한정한다. 실제 캠페인의 여기, 경계 또는 실측 입력을 정하지 않는다.

use crate::evaluate_rf_reference;
use rustfft::num_complex::Complex64;
use serde_json::json;

mod slab;

/// @brief 고정 입력 6건에 공통인 전도도(S/m)다.
const CONDUCTIVITY: f64 = 58_000_000.0;

/// @brief 고정 입력 6건에 공통인 투자율(H/m)이다.
const PERMEABILITY: f64 = 1.2566370614359173e-6;

/// @brief 공개 RC10의 독립 차분 및 줄 손실 시험에서 사전에 정한 상대차 상한이다.
const RELATIVE_LIMIT: f64 = 0.001;

/// @brief band_1~band_6의 주파수(Hz), 두께(m), 보존한 RC10 임피던스의 실수·허수부(Ω)다.
/// @see 검증 441의 RF 계산 전수.json 중 rc10 항목
/// @details 원문 SHA-256은 c7c27d32143b155da3f72f65ca431ec67cdde0361835c5588837ac8bfab723f2다.
const CASES: [(f64, f64, [f64; 2]); 6] = [
    (2.4e9, 0.5e-6, [0.03448637428366313, 0.0007895446979862514]),
    (2.4e9, 35.0e-6, [0.0063905979650249346, 0.006390597964924783]),
    (2.44175e9, 0.5e-6, [0.03448650116685585, 0.0008032786414389326]),
    (2.44175e9, 35.0e-6, [0.006445943197205596, 0.0064459431971099265]),
    (2.4835e9, 0.5e-6, [0.034486630237844, 0.000817012541201076]),
    (2.4835e9, 35.0e-6, [0.006500817260363408, 0.006500817260278036]),
];

/// @brief 공개 기준식으로 복소 임피던스를 구하고 산술 결과의 검증 범위를 확인한다.
fn reference(frequency_hz: f64, thickness_m: f64) -> Complex64
{
    let report = evaluate_rf_reference("symmetric-sheet", &json!({
        "frequency_hz": frequency_hz,
        "thickness_m": thickness_m,
        "conductivity_s_per_m": CONDUCTIVITY,
        "permeability_h_per_m": PERMEABILITY,
    })).unwrap();
    assert_eq!(report["current_definition"], "total_peak_surface_current_density_A_per_m");
    assert_eq!(report["phasor_convention"], "exp(+j*omega*t)");
    assert_eq!(report["applicability"], "requires_explicit_excitation_and_boundary_validation");
    for flag in ["native_executed", "physics_validated", "measurement_validated"]
    {
        assert_eq!(report[flag], false, "{flag}");
    }
    let pair = &report["sheet_impedance_ohm"];
    Complex64::new(pair[0].as_f64().unwrap(), pair[1].as_f64().unwrap())
}

/// @brief 두 해상도의 복소비와 독립 차분·기준식·고정 RC10 사이의 차이를 각각 대조한다.
#[test]
fn symmetric_sheet_diffusion_agrees_with_both_references()
{
    let mut maximum = [0.0_f64; 3];
    for (frequency, thickness, [real, imaginary]) in CASES
    {
        let recorded = Complex64::new(real, imaginary);
        let analytic = reference(frequency, thickness);
        let coarse = slab::integrate(frequency, thickness, 512).impedance_ohm;
        let fine = slab::integrate(frequency, thickness, 1024).impedance_ohm;
        for (peak, (label, ratio)) in maximum.iter_mut().zip([
            ("512/1024", coarse / fine),
            ("1024/기준식", fine / analytic),
            ("기준식/RC10", analytic / recorded),
        ])
        {
            let error = (ratio - 1.0).norm();
            assert!(error < RELATIVE_LIMIT, "{frequency} Hz, {thickness} m, {label} 상대차 {error:e}");
            *peak = f64::max(*peak, error);
        }
    }
    println!("임피던스 최대 상대차 512/1024 {:e}, 1024/기준식 {:e}, 기준식/RC10 {:e}",
        maximum[0], maximum[1], maximum[2]);
}

/// @brief 전계 크기 제곱의 두께 적분을 총 첨두 표면 전류 제곱당 손실 0.5 Re(Z)와 대조한다.
#[test]
fn symmetric_sheet_joule_integral_uses_total_peak_current()
{
    let mut maximum = 0.0_f64;
    for (frequency, thickness, _) in CASES
    {
        let analytic = reference(frequency, thickness);
        let fine = slab::integrate(frequency, thickness, 1024);
        let error = (fine.loss_per_current_squared / (0.5 * analytic.re) - 1.0).abs();
        assert!(error < RELATIVE_LIMIT, "{frequency} Hz, {thickness} m, 줄 손실 상대차 {error:e}");
        maximum = maximum.max(error);
    }
    println!("줄 손실 최대 상대차 {maximum:e}");
}

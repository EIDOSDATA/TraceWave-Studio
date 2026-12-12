//! @brief 정확한 원편파와 정규화 반올림으로 원편파처럼 보이는 타원편파를 구분한다.

use super::{analyze, norm};

mod recorded;

/// @brief 공통 위상과 방위각이 달라도 양방향 원편파의 축비는 정확히 1과 0 dB이다.
#[test]
fn exact_circles_have_unit_ratio_in_both_directions()
{
    for azimuth in [0.0, 30.0, 270.0]
    {
        for sign in [1.0, -1.0]
        {
            let value = analyze([1.0, 1.0], [-sign, sign], azimuth).unwrap();
            let report = &value.report;
            assert_eq!(report["axial_ratio_state"], "circular");
            assert_eq!(report["axial_ratio"].as_f64(), Some(1.0));
            assert_eq!(report["axial_ratio_db"].as_f64(), Some(0.0));
            assert_eq!(report["relative_phase_state"], "defined");
            assert!((report["relative_phase_deg"].as_f64().unwrap() - sign * 90.0).abs() < 1e-12);
            let (absent, present) = if sign > 0.0
            {
                (value.right, value.left)
            }
            else
            {
                (value.left, value.right)
            };
            assert_eq!(norm(absent), 0.0);
            assert!((norm(present) - 2.0).abs() < 1e-14);
        }
    }
}

/// @brief 7과 그다음 실수는 25로 나누면 같아지지만 원문에 있던 타원편파 차이는 보존한다.
#[test]
fn normalization_cannot_change_an_ellipse_to_a_circle()
{
    let adjacent = f64::from_bits(7.0_f64.to_bits() + 1);
    assert_ne!(adjacent, 7.0);
    assert_eq!(adjacent / 25.0, 7.0 / 25.0);
    for sign in [1.0, -1.0]
    {
        let theta = [7.0, 24.0];
        let exact = analyze(theta, [-sign * 24.0, sign * 7.0], 30.0).unwrap();
        let close = analyze(theta, [-sign * 24.0, sign * adjacent], 30.0).unwrap();
        assert_eq!(exact.report["axial_ratio_state"], "circular");
        assert_eq!(close.report["axial_ratio_state"], "elliptical");
        assert!(close.report["axial_ratio"].as_f64().unwrap() >= 1.0);
        assert!(close.report["axial_ratio_db"].as_f64().unwrap() >= 0.0);
    }
}

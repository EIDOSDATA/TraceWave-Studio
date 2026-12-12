//! @brief 표시 격자의 이음 조건, 축 방향과 dB 바닥의 경계값을 확인한다.

mod recorded;

use super::RadiationPattern;
use super::super::RadiationSample;

/// @brief θ 90°에서 각 φ 방향의 진폭과 절대 이득을 따로 둔다.
fn pattern(phi_deg: Vec<f64>) -> RadiationPattern
{
    let samples = (0..phi_deg.len()).map(|index|
    {
        let normalized_amplitude = [1_f64, 0.1, 0.001, 0.][index % 4];
        let decibels = (normalized_amplitude > 0.).then(|| 10. + 20. * normalized_amplitude.log10());
        RadiationSample { normalized_amplitude, decibels }
    }).collect();
    RadiationPattern { theta_deg: vec![90.], phi_deg, peak_dbi: Some(10.), samples }
}

/// @brief 첫 간격과 경계가 같아도 중간 열이 빠졌다면 이음을 만들지 않는다.
#[test]
fn only_a_full_uniform_turn_closes_each_row()
{
    let edges = |phi| pattern(phi).surface_edges().collect::<Vec<_>>();
    assert_eq!(edges(vec![5., 95., 185., 275.]), [[0, 1], [1, 2], [2, 3], [3, 0]]);
    assert_eq!(edges(vec![0., 90., 270.]), [[0, 1], [1, 2]]);
    assert_eq!(edges(vec![0., 90., 180.]), [[0, 1], [1, 2]]);
    assert_eq!(edges(vec![0., 180., 360.]), [[0, 1], [1, 2]]);
    assert_eq!(edges(vec![0., 180.]), [[0, 1]]);
    assert!(edges(vec![0.]).is_empty());
    assert!(edges(vec![]).is_empty());
}

/// @brief 방향별 절대 이득 대신 정규화 진폭으로 반경을 정하고 표시 원점의 원인을 구분한다.
#[test]
fn relative_radius_keeps_the_original_gain_and_separates_weak_and_zero_fields()
{
    let grid = pattern(vec![0., 90., 180., 270.]);
    let linear = grid.surface_point(0, 1, None).unwrap();
    assert_eq!(linear.radius, 0.1);
    assert!(linear.xyz[0].abs() < 1e-15 && linear.xyz[2].abs() < 1e-15);
    assert_eq!(linear.xyz[1], 0.1);
    let point = grid.surface_point(0, 1, Some(-40.)).unwrap();
    assert_eq!(point.radius, 0.5);
    assert_eq!(point.relative_db, Some(-20.));
    assert_eq!(point.xyz[1], 0.5);
    let boundary = grid.surface_point(0, 1, Some(-20.)).unwrap();
    assert_eq!(boundary.radius, 0.);
    assert!(!boundary.clipped);
    let weak = grid.surface_point(0, 2, Some(-40.)).unwrap();
    let zero = grid.surface_point(0, 3, Some(-40.)).unwrap();
    assert_eq!(weak.xyz, [0.; 3]);
    assert_eq!(zero.xyz, [0.; 3]);
    assert!(weak.clipped && zero.clipped);
    assert_eq!(weak.relative_db, Some(-60.));
    assert_eq!(zero.relative_db, None);
    assert_eq!(grid.sample(0, 2).unwrap().decibels, Some(-50.));
    assert_eq!(grid.sample(0, 3).unwrap().decibels, None);
    assert_eq!(grid.surface_point(0, 2, None).unwrap().radius, 0.001);
    assert!(!grid.surface_point(0, 3, None).unwrap().clipped);
}

/// @brief 공개 하한과 같은 범위에서만 투영하고 범위를 벗어난 좌표에 점을 만들지 않는다.
#[test]
fn surface_checks_floor_and_recorded_indices()
{
    let grid = pattern(vec![0.]);
    for floor in [-121., -9., f64::NAN, f64::NEG_INFINITY, f64::INFINITY]
    {
        assert!(grid.surface_point(0, 0, Some(floor)).is_none());
    }
    for floor in [-120., -10.]
    {
        assert_eq!(grid.surface_point(0, 0, Some(floor)).unwrap().radius, 1.);
    }
    assert!(grid.surface_point(1, 0, None).is_none());
    assert!(grid.surface_point(0, usize::MAX, None).is_none());
}

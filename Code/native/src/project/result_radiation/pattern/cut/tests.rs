//! @brief 직접 기록한 방향과 주파수를 선택할 때 결측과 영점의 의미를 구분한다.

mod recorded;

use super::super::{RadiationObservable, RadiationPattern, from_observations};
use crate::solver::{RadiationFrame, RadiationObservations};
use serde_json::json;

/// @brief θ가 다른 두 행에 서로 다른 방위각 값을 두어 행과 열의 혼동을 검출한다.
fn observations(phi_deg: Vec<f64>) -> RadiationObservations
{
    let frame = |frequency_hz, values: [f64; 8]|
    {
        let power_norm: Vec<_> = values.iter().map(|value| value * value).collect();
        let peak = power_norm.iter().copied().fold(0., f64::max);
        RadiationFrame
        {
            frequency_hz,
            normalized: power_norm.iter().map(|value| value / peak).collect(),
            power_norm,
            metrics: json!({"gain_linear": 10., "gain_dbi": 10.}),
            electric: [values.map(|value| [value, 0.]).to_vec(), vec![[0., 0.]; 8]],
        }
    };
    RadiationObservations
    {
        theta_deg: vec![0., 5.],
        phi_deg,
        radius_m: 1.,
        frames: vec![
            frame(2.5e9, [1., 1., 1., 1., 0.5, 0., 0.001, 0.25]),
            frame(2.8e9, [2., 2., 2., 2., 0.5, 2., 1., 0.]),
        ],
    }
}

/// @brief 선택 각도가 360°를 넘는 방향까지 원래 열과 θ 행을 찾아 영점과 작은 값을 유지한다.
#[test]
fn wrapped_cut_uses_the_selected_frequency_and_original_samples()
{
    let data = || observations(vec![5., 95., 185., 275.]);
    let first = from_observations(data(), 0, RadiationObservable::Total).unwrap();
    let indices = first.cut_phi_indices(3).unwrap();
    assert_eq!(indices, [Some(3), Some(0), Some(1), Some(2)]);
    let row = |pattern: &RadiationPattern| indices.map(|index| pattern.sample(1, index.unwrap()).unwrap());
    let samples = row(&first);
    assert_eq!(samples.map(|point| point.normalized_amplitude), [0.25, 0.5, 0., 0.001]);
    assert_eq!(samples[2].decibels, None);
    assert!((samples[3].decibels.unwrap() + 60.).abs() < 1e-12);
    let second = from_observations(data(), 1, RadiationObservable::Gain).unwrap();
    assert_eq!(second.peak_dbi, Some(10.));
    let gain = row(&second);
    assert_eq!(gain.map(|point| point.normalized_amplitude), [0., 0.25, 1., 0.5]);
    assert_eq!(gain[0].decibels, None);
    assert_eq!(gain[2].decibels, Some(10.));
    assert!((gain[3].decibels.unwrap() - 10. * 2.5_f64.log10()).abs() < 1e-12);
    assert!(from_observations(data(), 2, RadiationObservable::Total).is_err());
    assert_eq!(row(&first)[0].normalized_amplitude, 0.25);
}

/// @brief 비어 있는 직교 방향을 이웃 표본으로 채우거나 그 반대 방향까지 숨기지 않는다.
#[test]
fn sparse_cut_preserves_independent_directions_and_bounds()
{
    let grid = observations(vec![5., 94., 96., 275.]);
    let pattern = from_observations(grid, 0, RadiationObservable::Total).unwrap();
    assert_eq!(pattern.cut_phi_indices(0), Some([Some(0), None, None, Some(3)]));
    assert_eq!(pattern.cut_phi_indices(3), Some([Some(3), Some(0), None, None]));
    assert_eq!(pattern.cut_phi_indices(4), None);
    assert_eq!(pattern.cut_phi_indices(usize::MAX), None);
    assert!(pattern.sample(0, 4).is_none());
    assert!(pattern.sample(2, 0).is_none());
    assert!(pattern.sample(usize::MAX, 0).is_none());
    assert_eq!(pattern.phi_deg, [5., 94., 96., 275.]);
}

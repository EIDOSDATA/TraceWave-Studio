//! @brief 실제 기록이 있는 방향과 표시 반경, 주파수 변경 뒤 사용할 각도 선택을 검증한다.

use super::chart::{halves, radius};
use super::layout::{adjacent_plane, scale_text};
use super::markers::sample_text;
use tracewave_core::RadiationSample;

/// @brief 95°가 없어도 저장한 275°의 반쪽을 왼쪽 직교 곡선으로 표시한다.
#[test]
fn retains_opposite_cut_without_positive_orthogonal_sample()
{
    let recorded = [Some(1), None, Some(3), Some(4)];
    let traces = halves(recorded).collect::<Vec<_>>();
    assert_eq!(traces, vec![(4, -1., true), (1, 1., false), (3, -1., false)]);
    assert_eq!(halves([Some(0), None, None, None]).collect::<Vec<_>>(), vec![(0, 1., false)]);
}

/// @brief 네 방향의 부호는 선택 열이 격자의 마지막에 있어도 저장 순서와 독립적이다.
#[test]
fn plots_both_sides_of_the_recorded_planes()
{
    let traces = halves([Some(55), Some(1), Some(19), Some(37)]).collect::<Vec<_>>();
    assert!(traces.contains(&(55, 1., false)));
    assert!(traces.contains(&(19, -1., false)));
    assert!(traces.contains(&(1, 1., true)));
    assert!(traces.contains(&(37, -1., true)));
}

/// @brief φ 이동은 전체 열을 순환하고 기록이 없는 격자에서는 선택을 만들지 않는다.
#[test]
fn wraps_only_within_recorded_azimuths()
{
    assert_eq!(adjacent_plane(71, 72, true), Some(0));
    assert_eq!(adjacent_plane(0, 72, false), Some(71));
    assert_eq!(adjacent_plane(11, 12, false), Some(10));
    assert_eq!(adjacent_plane(12, 12, false), None);
    assert_eq!(adjacent_plane(0, 0, true), None);
}

/// @brief 그림 하한보다 작은 수와 영점, 미기록은 표에서 구분한다.
#[test]
fn preserves_measurements_below_the_display_floor()
{
    let low = RadiationSample { normalized_amplitude:0.001, decibels:Some(-60.) };
    let zero = RadiationSample { normalized_amplitude:0., decibels:None };
    assert_eq!(radius(low, None, true), 0.);
    assert_eq!(radius(low, None, false), 0.001);
    assert_eq!(sample_text(275., Some(low), None), "φ 275° · 진폭 0.00100000 · -60.00000000 dB");
    assert_eq!(sample_text(95., Some(zero), None), "φ 95° · 진폭 0.00000000 · −∞ dB");
    assert_eq!(sample_text(95., None, None), "φ 95° · 미기록");
}

/// @brief 절대 이득의 상한은 0 dB가 아닌 원본의 최대 dBi에 둔다.
#[test]
fn preserves_absolute_gain_scale_and_original_sample()
{
    let gain = RadiationSample { normalized_amplitude:0.1, decibels:Some(-14.) };
    assert_eq!(scale_text(true, Some(6.)), "-34.00~6.00 dBi");
    assert_eq!(scale_text(true, None), "-40.00~0.00 dB");
    assert_eq!(radius(gain, Some(6.), true), 0.5);
    assert_eq!(sample_text(90., Some(gain), Some(6.)), "φ 90° · 진폭 0.10000000 · -14.00000000 dBi");
    let direct = RadiationSample { normalized_amplitude:0.99991014, decibels:Some(-0.00078055) };
    assert_eq!(sample_text(5., Some(direct), None), "φ 5° · 진폭 0.99991014 · -0.00078055 dB");
}

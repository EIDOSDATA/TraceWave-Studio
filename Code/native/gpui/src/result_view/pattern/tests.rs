//! @brief 실제 기록이 있는 방향과 표시 반경, 주파수 변경 뒤 사용할 각도 선택을 검증한다.

use super::chart::{halves, radius};
use super::layout::{adjacent_plane, cut_layout, scale_text};
use super::markers::sample_text;
use tracewave_core::RadiationSample;

/// @brief 짧은 본문에 축과 범례를 함께 두고 충분히 큰 창에서는 원래 높이로 복귀한다.
#[test]
fn fits_cut_and_guide_in_the_same_viewport()
{
    use gpui::{px, size};

    assert_eq!(cut_layout(size(px(692.), px(259.))), (px(243.), true));
    assert_eq!(cut_layout(size(px(692.), px(320.))), (px(304.), true));
    assert_eq!(cut_layout(size(px(500.), px(320.))), (px(200.), false));
    assert_eq!(cut_layout(size(px(900.), px(710.))), (px(350.), false));
}

/// @brief 작은 창에서도 위아래 가장자리의 선택·반대 평면 표본을 직접 고를 수 있다.
#[test]
fn picks_outer_samples_near_both_poles_in_short_viewports()
{
    use super::interaction::pick;
    use gpui::{Bounds, point, px, size};

    let (height, _) = cut_layout(size(px(692.), px(259.)));
    let area = Bounds::new(point(px(0.), px(0.)), size(px(312.), height - px(2.)));
    let columns = [Some(0), None, Some(1), None];
    for (x, y, expected) in [(148., 27., [0, 1]), (164., 214., [1, 0])]
    {
        let cursor = point(px(x), px(y));
        assert_eq!(pick(area, cursor, &[5., 175.], columns, |_, _| Some(0.98894775)), Some(expected));
    }
}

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

/// @brief 도표의 실제 중심과 눈금 여백으로 계산한 좌표가 네 원본 열을 가리키는지 확인한다.
#[test]
fn picks_recorded_columns_on_both_sides()
{
    use super::interaction::pick;
    use gpui::{Bounds, point, px, size};

    let area = Bounds::new(point(px(10.), px(20.)), size(px(352.), px(252.)));
    let indices = [Some(7), Some(10), Some(1), Some(4)];
    let sample = |row, col|
    {
        (row == 1).then_some([0., 0.6, 0., 0., 0.4, 0., 0., 1., 0., 0., 0.8][col])
    };
    for (x, phi) in [(286., 7), (266., 10), (126., 1), (146., 4)]
    {
        let cursor = point(px(x), px(146.));
        assert_eq!(pick(area, cursor, &[0., 90., 180.], indices, sample), Some([1, phi]));
    }
}

/// @brief 미기록 방향이나 점 사이의 선, 표시 하한으로 모인 중심은 임의의 표본으로 바꾸지 않는다.
#[test]
fn rejects_missing_angles_lines_and_collapsed_samples()
{
    use super::interaction::pick;
    use gpui::{Bounds, point, px, size};

    let area = Bounds::new(point(px(0.), px(0.)), size(px(252.), px(252.)));
    let indices = [Some(0), None, None, None];
    for (x, y) in [(26., 126.), (176., 76.), (126., 126.), (226., 126.), (-1., 126.)]
    {
        let cursor = point(px(x), px(y));
        let selected = pick(area, cursor, &[0., 90., 110.], indices, |row, _| [Some(1.), None, Some(0.)][row]);
        assert_eq!(selected, None);
    }
    let between = point(px(176.), px(76.));
    assert_eq!(pick(area, between, &[0., 90.], indices, |_, _| Some(1.)), None);
}

/// @brief 극점에서 같은 위치에 겹치면 현재 평면을 유지하고 표시 배율에 따라 가장 가까운 기록을 고른다.
#[test]
fn respects_display_scale_and_keeps_the_selected_pole()
{
    use super::interaction::pick;
    use gpui::{Bounds, point, px, size};

    let area = Bounds::new(point(px(0.), px(0.)), size(px(252.), px(252.)));
    let indices = [Some(6), Some(9), Some(0), Some(3)];
    let pole = point(px(126.), px(26.));
    assert_eq!(pick(area, pole, &[0.], indices, |_, _| Some(1.)), Some([0, 6]));
    let gain = RadiationSample { normalized_amplitude: 0.1, decibels: Some(-14.) };
    let cursor = point(px(175.), px(127.));
    let select = |db| pick(area, cursor, &[90.], indices, |_, _| Some(radius(gain, Some(6.), db)));
    assert_eq!(select(false), None);
    assert_eq!(select(true), Some([0, 6]));
}

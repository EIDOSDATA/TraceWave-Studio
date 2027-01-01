//! @brief 3D 방사 시점과 선택한 방향의 화면 좌표, 범례 경계 및 직접 표본 선택을 검증한다.

use super::{camera::{Camera, Motion}, legend::{reading, ticks}, mesh::{COLORS, color_index, nearest}};
use tracewave_core::RadiationSurfacePoint;

/// @brief 좁은 그림에서는 축 끝과 레이블이 모서리에 남고 글자의 여백을 확보한다.
#[test]
fn compact_axes_keep_labels_in_the_corner()
{
    use gpui::{Bounds, point, px, size};

    for (w, h, inset) in [(251., 241., 30.), (252., 312., 30.), (870., 350., 46.)]
    {
        let bounds = Bounds::new(point(px(30.), px(40.)), size(px(w), px(h)));
        let (margin, length, label) = super::mesh::axis_layout(bounds);
        assert_eq!(margin, inset);
        assert!(margin - label >= 7.);
        assert!(label - length >= 8.);
    }
}

/// @brief 작은 창 두 배율에서 격자와 시점, 반경·이득의 판독값이 같은 본문에 나란히 들어간다.
#[test]
fn places_surface_readings_beside_short_plots()
{
    use gpui::{px, size};

    for height in [259., 330.]
    {
        let (chart, beside) = super::surface_layout(size(px(692.), px(height)));
        assert!(beside);
        assert_eq!(chart, px(height - 16.));
    }
}

/// @brief 본문이 좁으면 차트 위아래로 판독값을 내리고 큰 창에서는 격자 높이를 복원한다.
#[test]
fn reserves_space_for_stacked_surface_readings()
{
    use gpui::{px, size};

    assert_eq!(super::surface_layout(size(px(560.), px(480.))), (px(260.), false));
    assert_eq!(super::surface_layout(size(px(990.), px(570.))), (px(350.), false));
    assert_eq!(super::surface_layout(size(px(1132.), px(773.))), (px(350.), false));
}

/// @brief 승인 검수에서 사용한 회전·고도와 확대율을 키보드 및 보기 초기화로 재현한다.
#[test]
fn rotates_and_resets_the_orthographic_camera()
{
    let mut camera = Camera::default();
    for key in ["right", "up", "pageup"]
    {
        camera.apply(Motion::from_key(key).unwrap());
    }
    assert_eq!((camera.yaw, camera.pitch, camera.percent), (50, 39, 125));
    camera.apply(Motion::from_key("home").unwrap());
    assert_eq!(camera, Camera::default());
    assert_eq!(Motion::from_key("tab"), None);
}

/// @brief 반복 조작해도 고도와 배율이 허용 범위를 넘지 않고 방위각은 한 바퀴 뒤 원래 값이다.
#[test]
fn constrains_pitch_zoom_and_yaw()
{
    let mut camera = Camera::default();
    for _ in 0..24
    {
        camera.apply(Motion::Left);
        camera.apply(Motion::Up);
        camera.apply(Motion::ZoomIn);
    }
    assert_eq!((camera.yaw, camera.pitch, camera.percent), (35, 90, 300));
    for _ in 0..24
    {
        camera.apply(Motion::Right);
        camera.apply(Motion::Down);
        camera.apply(Motion::ZoomOut);
    }
    assert_eq!((camera.yaw, camera.pitch, camera.percent), (35, -90, 50));
}

/// @brief 확대 중심은 선택한 방향을 유지하고 좌표축과 깊이는 배율을 적용하지 않는다.
#[test]
fn zoom_keeps_the_marker_and_axis_orientation()
{
    let marker = [0.2, -0.3, 0.7];
    let point = [0.5, 0.1, 0.4];
    let mut camera = Camera::default();
    let base = camera.projection(marker);
    camera.apply(Motion::ZoomIn);
    let zoomed = camera.projection(marker);
    for axis in 0..2
    {
        let origin = base.project(marker)[axis];
        assert!((zoomed.project(marker)[axis] - origin).abs() < 1e-12);
        let expected = origin + 1.25 * (base.project(point)[axis] - origin);
        assert!((zoomed.project(point)[axis] - expected).abs() < 1e-12);
    }
    assert_eq!(base.direction(point), zoomed.direction(point));
    assert_eq!(base.project(point)[2], zoomed.project(point)[2]);
}

/// @brief 원본의 +Z가 화면 위쪽이고 같은 화면 위치에 겹친 점은 가까운 쪽을 선택한다.
#[test]
fn picks_only_near_recorded_points()
{
    let camera = Camera { yaw:0, pitch:0, percent:100 };
    let projection = camera.projection([0., 0., 0.]);
    assert_eq!(projection.project([0., 0., 1.]), [0., -1., 0.]);
    assert_eq!(projection.project([0., 1., 0.]), [1., 0., 0.]);
    assert_eq!(nearest([(4, 1., -0.2), (7, 1., 0.2), (5, 3., 0.8)].into_iter()), Some(7));
    assert_eq!(nearest([(2, 10., 0.)].into_iter()), Some(2));
    assert_eq!(nearest([(1, 10.1, 1.)].into_iter()), None);
    assert_eq!(nearest(std::iter::empty()), None);
}

/// @brief 표시 하한과 영점은 같은 반경이어도 원래 상대 dB의 표시는 달라야 한다.
#[test]
fn preserves_db_floor_and_clipped_readings()
{
    let mut point = RadiationSurfacePoint
    {
        xyz:[0.; 3], radius:0., amplitude:0.01, relative_db:Some(-40.), clipped:false,
    };
    assert_eq!(reading(point), "선택 반경 0.00000000 · 상대 -40.00000000 dB");
    point.amplitude = 0.001;
    point.relative_db = Some(-60.);
    point.clipped = true;
    assert_eq!(reading(point), "선택 반경 0.00000000 · 상대 -60.00000000 dB · 표시 하한 미만");
    point.amplitude = 0.;
    point.relative_db = None;
    assert!(reading(point).contains("−∞ dB"));
}

/// @brief 색과 범례의 하한 및 상한에 같은 정규화 반경을 사용한다.
#[test]
fn uses_relative_levels_for_the_radius_legend()
{
    assert_eq!(ticks(false), ["0", "0.5", "1"]);
    assert_eq!(ticks(true), ["-40.00 dB", "-20.00 dB", "0.00 dB"]);
    assert_eq!(color_index(0.), 0);
    assert_eq!(color_index(1.), COLORS - 1);
    assert_eq!(color_index(0.5), COLORS / 2);
}

/// @brief 관측량별 차트 이름에서 성분을 구분하고 3D 반경의 상대 단위를 유지한다.
#[test]
fn names_the_observable_without_applying_absolute_gain_to_the_mesh()
{
    use super::legend::chart_scale;

    assert_eq!(chart_scale("총 전계", true), "-40.00~0.00 dB");
    assert_eq!(chart_scale("총 전계", false), "정규화 진폭 0~1");
    for name in ["Eθ", "Eφ", "RHCP", "LHCP", "지향성", "이득", "실현 이득"]
    {
        assert_eq!(chart_scale(name, true), format!("{name} · 상대 -40.00~0.00 dB"));
        assert_eq!(chart_scale(name, false), format!("{name} · 정규화 진폭 0~1"));
    }
}

/// @brief 색 범위 하한보다 작은 값도 절대 측정값의 정밀도를 보존하고 음의 최댓값을 허용한다.
#[test]
fn keeps_the_stored_absolute_value_below_the_display_floor()
{
    use super::legend::absolute_reading;
    use tracewave_core::RadiationSample;

    let sample = RadiationSample { normalized_amplitude: 0.001, decibels: Some(-76.34588285) };
    assert_eq!(absolute_reading("실현 이득", Some(-16.34588285), Some(sample)).as_deref(),
        Some("실현 이득 최댓값 -16.34588285 dBi · 선택 -76.34588285 dBi"));
    assert_eq!(absolute_reading("Eφ", None, Some(sample)), None);
}

/// @brief 영 전계와 미기록은 모두 선형 반경만으로 판단할 수 없으므로 원래 상태를 따로 표시한다.
#[test]
fn distinguishes_missing_and_zero_absolute_samples()
{
    use super::legend::absolute_reading;
    use tracewave_core::RadiationSample;

    let zero = RadiationSample { normalized_amplitude: 0., decibels: None };
    assert_eq!(absolute_reading("이득", Some(3.), Some(zero)).as_deref(),
        Some("이득 최댓값 3.00000000 dBi · 선택 −∞ dBi"));
    assert_eq!(absolute_reading("이득", Some(3.), None).as_deref(),
        Some("이득 최댓값 3.00000000 dBi · 선택 미기록"));
}

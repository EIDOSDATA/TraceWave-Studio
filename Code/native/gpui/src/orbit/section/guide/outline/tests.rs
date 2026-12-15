//! @brief 절단평면의 방향과 시야에 따라 안내선이 한 선분 또는 네 모서리로 남는지 확인한다.

use super::{Vertex, segments};
use crate::orbit::{Camera, Envelope};
use crate::orbit::section::{Axis, Plane, guide::visible};
use gpui::{Bounds, point, px, size};
use std::f64::consts::FRAC_PI_2;

/// @brief 실제 메시 경계와 같은 종횡비에서 확대·이동한 카메라로 절단평면을 투영한다.
fn projected(axis: Axis, azimuth: f64, elevation: f64) -> [Vertex; 4]
{
    let envelope = Envelope::from_vertices([[0., 0., -0.035], [30., 10., 1.035]].iter());
    let bounds = Bounds::new(point(px(80.), px(150.)), size(px(550.), px(420.)));
    let camera = Camera { azimuth, elevation, zoom: 1.25, offset: [-2., 1.] };
    let project = camera.projector(bounds, camera.fit(envelope, bounds));
    let plane = Plane { axis, position: envelope.center[axis.index()], keep_high: false };
    plane.corners(envelope).map(|corner| project(&corner))
}

/// @brief 축과 고도 부호가 달라져도 한 줄로 보이는 네 점의 전체 범위를 정확히 한 번만 잇는다.
#[test]
fn edge_on_planes_keep_both_extremes_once()
{
    for (axis, azimuth, elevation) in [
        (Axis::X, 0., 0.42), (Axis::X, 0., -0.42),
        (Axis::Y, FRAC_PI_2, 0.42), (Axis::Z, 0.3, 0.),
    ]
    {
        let points = projected(axis, azimuth, elevation);
        let mut lines = segments(points);
        let (a, b) = lines.next().unwrap();
        assert!(lines.next().is_none());
        for p in points
        {
            assert!((a.x.min(b.x) - 1e-8..=a.x.max(b.x) + 1e-8).contains(&p.x));
            assert!((a.y.min(b.y) - 1e-8..=a.y.max(b.y) + 1e-8).contains(&p.y));
        }
    }
}

/// @brief 회전하여 분리된 모서리와 매우 얇은 사각형은 순서대로 유지한다.
#[test]
fn oblique_planes_keep_the_four_original_edges()
{
    for points in [projected(Axis::X, 0.3, 0.42), projected(Axis::Y, 0., 0.42), projected(Axis::Z, 0., 0.0001)]
    {
        let lines = segments(points).collect::<Vec<_>>();
        assert_eq!(lines.len(), 4);
        for (i, (a, b)) in lines.iter().enumerate()
        {
            let next = points[(i + 1) % 4];
            assert_eq!((a.x, a.y), (points[i].x, points[i].y));
            assert_eq!((b.x, b.y), (next.x, next.y));
        }
    }
}

/// @brief 양 끝이 화면 밖에 있어도 겹친 변을 하나로 합친 다음 화면 안쪽만 남긴다.
#[test]
fn clip_after_collapsing_overlapping_edges()
{
    let points = [-30., 60., 130., 40.].map(|x| Vertex { x, y: 5., depth: -x });
    let lines = segments(points).filter_map(|(a, b)| visible(a, b, [0., 0., 100., 20.])).collect::<Vec<_>>();
    assert_eq!(lines, vec![([0., 5.], [100., 0.])]);
    assert!(segments(points).all(|(a, b)| visible(a, b, [150., 0., 200., 20.]).is_none()));
}

/// @brief 점으로 축소되거나 화면 좌표가 유효하지 않은 입력에서는 파선을 만들지 않는다.
#[test]
fn degenerate_or_invalid_outline_is_empty()
{
    let mut points = [Vertex { x: 1., y: 2., depth: 3. }; 4];
    assert_eq!(segments(points).count(), 0);
    points[2].x = 5.;
    points[1].y = f64::NAN;
    assert_eq!(segments(points).count(), 0);
    points[1].y = f64::INFINITY;
    assert_eq!(segments(points).count(), 0);
}

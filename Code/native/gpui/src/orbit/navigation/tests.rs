//! @brief 회전한 정투영에서도 포인터가 가리키는 메시 위치와 키보드 맞춤을 보존한다.

use super::*;
use gpui::{point, px, size};

/// @brief 중심에서 벗어난 실제 정점이 두 창 비율과 회전각에서 같은 위치와 깊이에 남는다.
#[test]
fn wheel_keeps_projected_vertex_and_depth()
{
    let model = [[-8., -4., -1.], [22., 6., 3.]];
    let envelope = Envelope::from_vertices(model.iter());
    let vertex = [1., 4., 2.];
    for (w, h) in [(545., 440.), (1094., 440.), (340., 500.)]
    {
        let bounds = Bounds::new(point(px(81.), px(105.)), size(px(w), px(h)));
        let mut camera = Camera::default();
        for _ in 0..16
        {
            let view = camera.fit(envelope, bounds);
            let original = camera.projector(bounds, view)(&vertex);
            let cursor = point(px(original.x as f32), px(original.y as f32));
            for step in [1., 1., 0.5, -1., -0.5, -1.]
            {
                camera.zoom_at(bounds, envelope, cursor, step);
                let next = camera.projector(bounds, view)(&vertex);
                assert!((next.x - original.x).abs() < 0.0001);
                assert!((next.y - original.y).abs() < 0.0001);
                assert_eq!(next.depth, original.depth);
            }
            assert!((camera.zoom - 1.).abs() < 1e-12);
            assert!(camera.offset.iter().all(|value| value.abs() < 1e-12));
            camera.change(Action::Turn(0.3));
        }
    }
}

/// @brief 배율 상한과 하한에서는 실제 변화량만 사용하고 같은 방향의 휠을 더 돌려도 화면이 밀리지 않는다.
#[test]
fn clamped_zoom_uses_effective_scale()
{
    let envelope = Envelope::from_vertices([[0.; 3], [8., 3., 1.]].iter());
    let bounds = Bounds::new(point(px(22.), px(80.)), size(px(620.), px(250.)));
    let pointer = point(px(440.), px(193.));
    for (steps, limit) in [(20., 16.), (-20., 0.25)]
    {
        let mut camera = Camera::default();
        let view = camera.fit(envelope, bounds);
        let center = bounds.center();
        camera.zoom_at(bounds, envelope, pointer, steps);
        assert_eq!(camera.zoom, limit);
        let projected = camera.projector(bounds, view)(&envelope.center);
        let dx = f64::from(pointer.x - center.x);
        let dy = f64::from(pointer.y - center.y);
        assert!((projected.x + limit * dx - f64::from(pointer.x)).abs() < 1e-8);
        assert!((projected.y + limit * dy - f64::from(pointer.y)).abs() < 1e-8);
        let offset = camera.offset;
        camera.zoom_at(bounds, envelope, center, steps);
        assert_eq!(camera.offset, offset);
    }
}

/// @brief 단추와 키보드 확대는 직전 시야 중심을, 선택 맞춤은 방향을 보존하고 전체 보기는 초기화한다.
#[test]
fn keyboard_zoom_keeps_center_and_fit_clears_offset()
{
    let bounds = Bounds::new(point(px(22.), px(80.)), size(px(620.), px(250.)));
    let envelope = Envelope::from_vertices([[0.; 3], [8., 3., 1.]].iter());
    let mut camera = Camera::default();
    camera.change(Action::Turn(0.3));
    camera.zoom_at(bounds, envelope, point(px(440.), px(193.)), 1.);
    let moved = camera;
    assert_ne!(moved.offset, [0.; 2]);
    camera.change(Action::Scale(1.25));
    assert_eq!(camera.offset, moved.offset);
    camera.change(Action::Selection);
    assert_eq!(camera.offset, [0.; 2]);
    assert_eq!(camera.zoom, 1.);
    assert_eq!(camera.azimuth, moved.azimuth);
    camera = moved;
    camera.change(Action::Fit);
    assert!(camera == Camera::default());
}

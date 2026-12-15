//! @brief 실제 투영 좌표로 이동량을 대조하고 영역 변경과 외부 놓기를 거부한다.

use super::*;
use crate::orbit::camera::Action;
use gpui::{point, px, size};

/// @brief 회전과 포인터 확대 뒤에도 눌렀을 때의 정점이 이동량만큼 움직이고 깊이와 배율은 유지된다.
#[test]
fn projection_follows_pointer_after_zoom_and_rotation()
{
    let envelope = Envelope::from_vertices([[0.; 3], [30., 10., 1.]].iter());
    let vertex = [10., 5., 1.];
    for (width, height) in [(540., 436.), (1090., 436.), (300., 480.)]
    {
        let bounds = Bounds::new(point(px(50.), px(31.)), size(px(width), px(height)));
        let mut camera = Camera::default();
        camera.change(Action::Turn(0.6));
        camera.zoom_at(bounds, envelope, point(px(141.), px(136.)), 1.);
        let view = camera.fit(envelope, bounds);
        let original = camera.projector(bounds, view)(&vertex);
        let origin = point(px(original.x as f32), px(original.y as f32));
        let pan = Pan::begin(camera, envelope, bounds, origin).unwrap();
        let start = camera;
        for (dx, dy) in [(6., 2.), (-18., 32.), (-30., 54.), (0., 0.)]
        {
            let next = origin + point(px(dx), px(dy));
            camera.offset = pan.offset_at(Some(bounds), next).unwrap();
            let moved = camera.projector(bounds, view)(&vertex);
            assert!((moved.x - original.x - f64::from(dx)).abs() < 1e-4);
            assert!((moved.y - original.y - f64::from(dy)).abs() < 1e-4);
            assert_eq!(moved.depth, original.depth);
            assert_eq!(camera.zoom, start.zoom);
        }
        assert!(camera == start);
    }
}

/// @brief 영역을 벗어나거나 시야 경계가 바뀌면 이동 좌표를 만들지 않는다.
#[test]
fn outside_and_stale_positions_are_rejected()
{
    let envelope = Envelope::from_vertices([[0.; 3], [1.; 3]].iter());
    let bounds = Bounds::new(point(px(11.), px(15.)), size(px(330.), px(500.)));
    let shifted = Bounds::new(point(px(12.), px(15.)), bounds.size);
    let outside = point(px(10.), px(88.));
    let camera = Camera::default();
    assert!(Pan::begin(camera, envelope, bounds, outside).is_none());
    let pan = Pan::begin(camera, envelope, bounds, bounds.center()).unwrap();
    assert!(pan.offset_at(None, bounds.center()).is_none());
    assert!(pan.offset_at(Some(shifted), bounds.center()).is_none());
    assert!(pan.offset_at(Some(bounds), outside).is_none());
}

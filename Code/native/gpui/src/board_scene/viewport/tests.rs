//! @brief 기판 가장자리 확대, 화면 이동, 창 크기 변경과 전체 보기의 좌표 보존을 확인한다.

use super::{Drawing, Viewport};
use gpui::{Bounds, Pixels, point, px, size};
use serde_json::json;

/// @brief 화면 원점과 다른 곳에 놓인 기판으로 실제 캔버스의 여백을 재현한다.
fn scene() -> (Drawing, Bounds<Pixels>)
{
    let drawing = Drawing::from_scene(&json!({ "board": { "width": 30., "height": 10. } }));
    let bounds = Bounds::new(point(px(124.), px(96.)), size(px(632.), px(252.)));
    (drawing, bounds)
}

/// @brief 줌의 두 한계에서도 기판 끝점은 포인터에서 벗어나지 않는다.
#[test]
fn edge_stays_at_pointer_at_both_limits()
{
    let (drawing, bounds) = scene();
    let mut view = Viewport::default();
    let target = [26., 5.5];
    let cursor = view.projection(&drawing, bounds).apply(target);
    for (steps, expected) in [(1., 1.25), (-1., 1.), (24., 16.), (1., 16.), (-48., 0.25), (-1., 0.25)]
    {
        view.zoom_at(&drawing, bounds, cursor, steps);
        assert_eq!(view.zoom(), expected);
        assert_eq!(view.projection(&drawing, bounds).apply(target), cursor);
    }
}

/// @brief 이동의 두 축과 역투영을 대조하고 창과 도구 배율이 바뀌어도 중심 좌표를 유지한다.
#[test]
fn pan_tracks_pointer_and_keeps_model_center_across_resize()
{
    let (drawing, bounds) = scene();
    let mut view = Viewport::default();
    let start = bounds.center();
    let end = start + point(px(24.), px(14.));
    let anchor = view.projection(&drawing, bounds).model(start);
    assert_eq!(anchor, [15., 5.]);
    view.place_anchor(&drawing, bounds, anchor, end);
    let moved = view.projection(&drawing, bounds);
    assert_eq!(moved.apply(anchor), end);
    assert_eq!(moved.model(end), anchor);
    let center = moved.model(start);
    assert!(center[0] < anchor[0] && center[1] > anchor[1]);
    let wider = Bounds::new(bounds.origin, size(px(1024.), px(512.)));
    view.zoom_by(1.);
    assert_eq!(view.projection(&drawing, wider).model(wider.center()), center);
    view = Viewport::default();
    assert_eq!(view.zoom(), 1.);
    assert_eq!(view.projection(&drawing, bounds).apply(anchor), start);
}

/// @brief 기판의 배율과 캔버스 크기가 달라도 같은 방향키로 같은 화면 거리만큼 옮기고 돌아온다.
#[test]
fn keyboard_pan_uses_screen_distance_at_every_zoom()
{
    let (drawing, normal) = scene();
    let wide = Bounds::new(normal.origin, size(px(979.), px(473.)));
    for bounds in [normal, wide]
    {
        for steps in [-20., 0., 1., 20.]
        {
            let mut view = Viewport::default();
            view.zoom_by(steps);
            let start = bounds.center();
            let center = view.projection(&drawing, bounds).model(start);
            let delta = point(px(24.), px(24.));
            view.pan_by(&drawing, bounds, delta);
            assert_eq!(view.projection(&drawing, bounds).apply(center), start + delta);
            view.pan_by(&drawing, bounds, point(px(-24.), px(-24.)));
            assert_eq!(view.projection(&drawing, bounds).apply(center), start);
        }
    }
}

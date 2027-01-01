//! @brief 도체의 끝점과 새 도형에서 동일한 중심을 선택하고 단위와 투영을 보존하는지 확인한다.

use super::{Anchor, Drawing, Endpoint, SnapTargets};
use crate::board_scene::Viewport;
use gpui::{Bounds, Pixels, point, px, size};
use serde_json::json;
use tracewave_core::LengthDisplayUnit;
use uuid::Uuid;

const LAYER: Uuid = Uuid::from_u128(1);
const OTHER: Uuid = Uuid::from_u128(2);
const ARC: Uuid = Uuid::from_u128(3);
const LINE: Uuid = Uuid::from_u128(4);
const CENTER: [f64; 2] = [18.25, 7.25];
const SNAP: SnapTargets = SnapTargets { snapping: true, constraints: false };

/// @brief 기판 중심과 격자에서 벗어난 원호와 이동 가능한 직선을 같은 층에 둔다.
fn scene() -> (Drawing, Bounds<Pixels>)
{
    let drawing = Drawing::from_scene(&json!({
        "board": { "width": 30., "height": 10. },
        "shapes": [
            { "id": ARC, "kind": "arc_path", "layer_id": LAYER, "center": CENTER,
              "radius": 1.25, "start_angle": 0., "sweep_angle": 90., "width": 0.3, "endpoint_mask": 3 },
            { "id": LINE, "kind": "line_path", "layer_id": LAYER,
              "start": [4., 4.5], "end": [26., 5.5], "width": 2., "endpoint_mask": 3 }
        ]
    }));
    (drawing, Bounds::new(point(px(125.), px(94.)), size(px(632.), px(252.))))
}

/// @brief 확대 후에도 8 DIP 안의 중심은 끝점 미리보기와 새 도형 모두 같은 원문 좌표로 맞춘다.
#[test]
fn center_matches_endpoint_and_new_line_after_pan()
{
    let (drawing, bounds) = scene();
    let mut view = Viewport::default();
    for steps in [0., 1., 2.]
    {
        view.zoom_by(steps);
        view.pan_by(&drawing, bounds, point(px(24.), px(14.)));
        let projection = view.projection(&drawing, bounds);
        let pointer = projection.apply(CENTER) + point(px(3.), px(-2.));
        let picked = drawing.pick_point(&projection, pointer, SNAP, Some(LAYER), None, |_| true);
        assert!(matches!(picked.anchor, Some(Anchor::ArcCenter { id }) if id == ARC));
        assert_eq!(picked.position, CENTER);
        let preview = drawing.endpoint_preview(LINE, Endpoint::End, &projection, pointer, true).unwrap();
        assert_eq!(preview.target, CENTER);
        assert_eq!(preview.description(LengthDisplayUnit::Millimeter),
            "같은 층 원호 중심 · X 18.250000 mm · Y 7.250000 mm");
        assert!(picked.description(LengthDisplayUnit::Micrometer).contains("X 18250.000000"));
        assert!(picked.description(LengthDisplayUnit::Meter).contains("Y 0.007250"));
    }
}

/// @brief 다른 층, 대상 제외, 고정 반지름과 스냅 해제는 중심을 후보로 내놓지 않는다.
#[test]
fn center_respects_layers_radius_exclusion_and_snap_switch()
{
    let (drawing, bounds) = scene();
    let projection = drawing.projection(bounds, 1.);
    let pointer = projection.apply(CENTER);
    for (layer, excluded) in [(Some(OTHER), None), (None, None), (Some(LAYER), Some(ARC))]
    {
        let picked = drawing.pick_point(&projection, pointer, SNAP, layer, excluded, |_| true);
        assert!(!matches!(picked.anchor, Some(Anchor::ArcCenter { .. })));
    }
    let blocked = drawing.pick_point(&projection, pointer, SNAP, Some(LAYER), None, |p| p != CENTER);
    assert!(!matches!(blocked.anchor, Some(Anchor::ArcCenter { .. })));
    for constraints in [false, true]
    {
        let targets = SnapTargets { snapping: false, constraints };
        let free = drawing.pick_point(&projection, pointer, targets, Some(LAYER), None, |_| true);
        assert!(free.anchor.is_none());
    }
    let far = drawing.pick_point(&projection, pointer + point(px(9.), px(0.)), SNAP, Some(LAYER), None, |_| true);
    assert!(!matches!(far.anchor, Some(Anchor::ArcCenter { .. })));
    assert!(drawing.endpoint_preview(ARC, Endpoint::End, &projection, pointer, true).is_none());
}

/// @brief 같은 위치의 실제 끝점은 중심보다 우선해 기존 구속 후보를 유지한다.
#[test]
fn coincident_endpoint_takes_precedence_over_center()
{
    let (mut drawing, bounds) = scene();
    drawing.paths.get_mut(&LINE).unwrap().curve = super::Curve::Line([[4., 4.5], CENTER]);
    let projection = drawing.projection(bounds, 1.);
    let targets = SnapTargets { snapping: true, constraints: true };
    let picked = drawing.pick_point(&projection, projection.apply(CENTER), targets, Some(LAYER), None, |_| true);
    assert!(matches!(picked.anchor, Some(Anchor::Endpoint { id, end: Endpoint::End }) if id == LINE));
}

const HORIZONTAL: Uuid = Uuid::from_u128(5);
const VERTICAL: Uuid = Uuid::from_u128(6);

/// @brief 기존 직선과 별개인 두 선을 원호 중심과 같은 위치에서 교차시킨다.
fn crossed_scene() -> (Drawing, Bounds<Pixels>)
{
    let (mut drawing, bounds) = scene();
    for (id, points) in [
        (HORIZONTAL, [[16.25, 7.25], [20.75, 7.25]]),
        (VERTICAL, [[18.25, 6.5], [18.25, 9.]]),
    ]
    {
        drawing.paths.insert(id, super::super::Path {
            curve: super::Curve::Line(points), layer: Some(LAYER), editable: 3,
        });
    }
    (drawing, bounds)
}

/// @brief 같은 위치의 중심이 우선하며 중심이 없으면 새 선과 기존 끝점에 동일한 교차점을 제공한다.
#[test]
fn crossing_matches_preview_after_zoom_and_pan()
{
    let (mut drawing, bounds) = crossed_scene();
    let projection = drawing.projection(bounds, 1.);
    let center = drawing.pick_point(&projection, projection.apply(CENTER), SNAP, Some(LAYER), None, |_| true);
    assert!(matches!(center.anchor, Some(Anchor::ArcCenter { .. })));
    drawing.paths.remove(&ARC);
    let mut view = Viewport::default();
    for steps in [0., 1., 2.]
    {
        view.zoom_by(steps);
        view.pan_by(&drawing, bounds, point(px(24.), px(14.)));
        let projection = view.projection(&drawing, bounds);
        let pointer = projection.apply(CENTER) + point(px(3.), px(-2.));
        let picked = drawing.pick_point(&projection, pointer, SNAP, Some(LAYER), None, |_| true);
        assert!(picked.anchor == Some(Anchor::Intersection { first: HORIZONTAL, second: VERTICAL }));
        assert_eq!(picked.position, CENTER);
        let preview = drawing.endpoint_preview(LINE, Endpoint::End, &projection, pointer, true).unwrap();
        assert_eq!(preview.target, CENTER);
        assert_eq!(preview.description(LengthDisplayUnit::Millimeter),
            "같은 층 선분 교차점 · X 18.250000 mm · Y 7.250000 mm");
    }
}

/// @brief 끄기, 다른 층, 고정 반지름, 거리 초과, 이동 중인 선은 교차점을 제안하지 않는다.
#[test]
fn crossing_honors_layer_radius_and_moving_path()
{
    let (mut drawing, bounds) = crossed_scene();
    drawing.paths.remove(&ARC);
    let projection = drawing.projection(bounds, 1.);
    let pointer = projection.apply(CENTER);
    let absent = |picked: super::PickedPoint| !matches!(picked.anchor, Some(Anchor::Intersection { .. }));
    for excluded in [HORIZONTAL, VERTICAL]
    {
        assert!(absent(drawing.pick_point(&projection, pointer, SNAP, Some(LAYER), Some(excluded), |_| true)));
    }
    for constraints in [false, true]
    {
        let off = SnapTargets { snapping: false, constraints };
        assert!(absent(drawing.pick_point(&projection, pointer, off, Some(LAYER), None, |_| true)));
    }
    assert!(absent(drawing.pick_point(&projection, pointer, SNAP, Some(LAYER), None, |p| p != CENTER)));
    let far = pointer + point(px(6.), px(6.));
    assert!(absent(drawing.pick_point(&projection, far, SNAP, Some(LAYER), None, |_| true)));
    drawing.paths.get_mut(&VERTICAL).unwrap().layer = Some(OTHER);
    for layer in [None, Some(LAYER), Some(OTHER)]
    {
        assert!(absent(drawing.pick_point(&projection, pointer, SNAP, layer, None, |_| true)));
    }
}

/// @brief 고정 소수 여섯 자리보다 정밀한 양쪽 좌표는 m과 mm 안내 모두에서 다시 읽을 수 있어야 한다.
#[test]
fn feedback_round_trips_submicrometer_snap_coordinates()
{
    let point = super::PickedPoint::free([18.25012512345, 7.25037512345]);
    let meter = point.axis_labels(LengthDisplayUnit::Meter);
    assert_eq!(meter, ["X 0.01825012512345 m", "Y 0.00725037512345 m"]);
    for unit in LengthDisplayUnit::CHOICES
    {
        let labels = point.axis_labels(unit);
        let description = point.description(unit);
        for (axis, coordinate) in labels.iter().zip(point.position)
        {
            assert!(description.contains(axis));
            let shown: f64 = axis.split_whitespace().nth(1).unwrap().parse().unwrap();
            let expected = unit.from_mm(coordinate);
            assert!((shown - expected).abs() <= 2. * f64::EPSILON * expected.abs());
        }
    }
}

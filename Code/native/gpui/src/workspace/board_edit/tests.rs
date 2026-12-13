//! @brief 창과 도면의 수명, 한 번만 가능한 확정, 단위가 다른 스냅 표시를 확인한다.

use super::{BoardEdit, Drag};
use crate::board_scene::{Drawing, Endpoint};
use gpui::{Bounds, Pixels, point, px, size};
use serde_json::json;
use tracewave_core::LengthDisplayUnit;
use uuid::Uuid;

/// @brief 시험 도면의 실제 외곽과 끝점 위치를 정한다.
fn canvas() -> Bounds<Pixels>
{
    Bounds::new(point(px(40.), px(80.)), size(px(480.), px(250.)))
}

/// @brief 같은 좌표라도 활성 창, 저장 개정, 최초 도면 크기와 최소 이동을 모두 만족해야 한다.
#[test]
fn release_requires_active_original_canvas_and_revision()
{
    let bounds = canvas();
    let revision = Uuid::from_u128(2);
    let drag = Drag::new(Uuid::from_u128(1), Endpoint::End, revision, bounds, bounds.center());
    let release = bounds.center() + point(px(2.), px(0.));
    assert!(drag.can_finish(true, Some(bounds), release, revision));
    assert!(!drag.can_finish(false, Some(bounds), release, revision));
    assert!(!drag.can_finish(true, None, release, revision));
    assert!(!drag.can_finish(true, Some(bounds), bounds.center(), revision));
    assert!(!drag.can_finish(true, Some(bounds), release, Uuid::nil()));
    assert!(!drag.can_finish(true, Some(bounds), point(px(30.), px(90.)), revision));
    let mut resized = bounds;
    resized.size.width += px(2.);
    assert!(!drag.can_finish(true, Some(resized), release, revision));
}

/// @brief 실제 스냅 후보가 있더라도 취소하면 놓기와 중복 놓기 모두 코어로 보낼 요청이 없다.
#[test]
fn cancelling_a_grid_preview_drops_the_pending_commit()
{
    let bounds = canvas();
    let id = Uuid::from_u128(1);
    let drawing = Drawing::from_scene(&json!({
        "board": { "width": 30.0, "height": 10.0 },
        "shapes": [{ "kind": "line_path", "id": id, "start": [4.0, 4.5],
            "end": [26.0, 5.5], "width": 2.0, "endpoint_mask": 2 }]
    }));
    let projection = drawing.projection(bounds, 1.0);
    let initial = projection.apply([26.0, 5.5]);
    let mut drag = Drag::new(id, Endpoint::End, Uuid::from_u128(2), bounds, initial);
    drag.preview = drawing.endpoint_preview(id, Endpoint::End, &projection, projection.apply([28.1, 6.1]), true);
    let mut edit = BoardEdit { drag: Some(drag), ..BoardEdit::default() };
    let preview = edit.preview(id).unwrap();
    assert_eq!(preview.target, [28.0, 6.0]);
    assert!(preview.description(LengthDisplayUnit::Micrometer).contains("X 28000.000000 µm"));
    assert!(preview.description(LengthDisplayUnit::Millimeter).contains("격자 스냅"));
    assert!(edit.take_drag().is_some());
    assert!(edit.preview(id).is_none());
    assert!(edit.take_drag().is_none());
}

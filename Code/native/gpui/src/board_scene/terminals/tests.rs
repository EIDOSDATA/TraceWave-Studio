//! @brief 숨긴 층, 양단 중복과 확대 경계에서 단자 표식의 대상을 검증한다.

use super::{Bounds, Drawing, LayerVisibility, Projection, Uuid, markers, px};
use gpui::{point, size};
use serde_json::json;

/// @brief 같은 이름이더라도 원래 ID를 유지하며 숨긴 도체를 다른 도체로 바꾸지 않는다.
#[test]
fn hidden_and_missing_terminals_keep_their_ids()
{
    let layer = Uuid::from_u128(1);
    let id = Uuid::from_u128(2);
    let absent = Uuid::from_u128(3);
    let drawing = Drawing::from_scene(&json!({
        "shapes":[{"id":id,"label":"도체","kind":"line_path","layer_id":layer,"start":[1.0,2.0],"end":[4.0,2.0],"width":0.3}]
    }));
    let mut visibility = LayerVisibility::default();
    visibility.hidden_layers.insert(layer);
    let pair = drawing.terminal_preview([Some(id), Some(absent)], &visibility);
    assert!(pair.sides.iter().all(|side| !side.visible));
    let name = pair.accessible_name();
    assert!(name.contains("숨김") && name.contains("도면에 없음"));
    assert!(name.contains(&id.to_string()) && name.contains(&absent.to_string()));
    visibility.hidden_layers.clear();
    assert!(drawing.terminal_preview([Some(id), None], &visibility).sides[0].visible);
}

/// @brief 두 쪽 모두 미정이면 중복 오류가 아니며 같은 도체를 골랐을 때만 경고한다.
#[test]
fn distinguishes_unassigned_and_duplicate_pairs()
{
    let drawing = Drawing::from_scene(&json!({}));
    let visibility = LayerVisibility::default();
    let empty = drawing.terminal_preview([None; 2], &visibility);
    assert!(!empty.duplicate);
    assert_eq!(empty.accessible_name().matches("미정").count(), 2);
    let same = drawing.terminal_preview([Some(Uuid::from_u128(1)); 2], &visibility);
    assert!(same.duplicate && same.accessible_name().contains("같은 도체"));
}

/// @brief 확대 후 양 끝이 모두 화면을 벗어나는 선분과 완전히 가려진 선분을 구별한다.
#[test]
fn anchors_only_on_visible_segments()
{
    let bounds = Bounds::new(point(px(0.), px(0.)), size(px(200.), px(100.)));
    let projection = Projection { center: [0., 0.], scale: 1., anchor: bounds.center() };
    let crossing = [[-200., 0.], [125., 0.]];
    assert_eq!(markers::anchor(&crossing, &projection, bounds), Some(bounds.center()));
    assert_eq!(markers::anchor(&[[200., 0.], [250., 0.]], &projection, bounds), None);
    assert_eq!(markers::anchor(&[[0., 100.], [1., 100.]], &projection, bounds), None);
}

/// @brief 같은 위치의 두 도체도 번호를 분리하고 가장자리에서 글자가 잘리지 않도록 한다.
#[test]
fn terminal_numbers_fit_and_do_not_overlap()
{
    let bounds = Bounds::new(point(px(5.), px(5.)), size(px(300.), px(200.)));
    for at in [bounds.center(), bounds.origin, bounds.bottom_right()]
    {
        let first = markers::position(at, 0, bounds, None).unwrap();
        let second = markers::position(at, 1, bounds, Some(first)).unwrap();
        assert!((second.x - first.x).abs() >= px(23.) || (second.y - first.y).abs() >= px(23.));
    }
}

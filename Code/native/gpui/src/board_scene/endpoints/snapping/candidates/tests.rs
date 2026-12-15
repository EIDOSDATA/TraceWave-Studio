//! @brief 포인터를 고정한 채 후보를 바꾸고 실제 확정에서 같은 도체를 고르는지 확인한다.

use super::{Anchor, Coordinate, PickedPoint, Projection, SnapPointer};
use crate::board_scene::{Drawing, Endpoint};
use gpui::{point, px};
use serde_json::json;
use uuid::Uuid;

const CENTER: Coordinate = [18.25, 7.25];
const END: Coordinate = [18.25, 7.];
const LINE: Uuid = Uuid::from_u128(1);
const FIRST: Uuid = Uuid::from_u128(2);
const SECOND: Uuid = Uuid::from_u128(3);
const CONTACT: Anchor = Anchor::Endpoint { id: SECOND, end: Endpoint::Start };
const CROSSING: Anchor = Anchor::Intersection { first: FIRST, second: SECOND };

/// @brief 교차점과 수직선 시작점이 포인터 반경 안에 있는 투영이다.
fn projection() -> Projection
{
    Projection { center: [18.25, 7.16], scale: 32., anchor: point(px(320.), px(180.)) }
}

/// @brief 나열 순서와 거리순을 다르게 놓아 방향과 처음으로의 복귀를 확인한다.
fn choose(input: SnapPointer, view: &Projection) -> PickedPoint
{
    input.choose(view, [(END, CONTACT), (CENTER, CROSSING)].into_iter()).unwrap()
}

/// @brief 가까운 교차점을 먼저 보여 주고 클릭 직전 같은 포인터 입력을 한 번 더 받아도 전환한 끝점을 유지한다.
#[test]
fn cycles_from_closest_to_endpoint_and_back()
{
    let view = projection();
    let first = choose(view.anchor.into(), &view);
    assert!(first.anchor == Some(CROSSING));
    assert!(first.cycle_hint().unwrap().contains("후보 2개 중 1번째"));
    let second = choose(first.next_candidate().unwrap(), &view);
    assert!(second.anchor == Some(CONTACT));
    assert_eq!(second.position, END);
    assert!(second.cycle_hint().unwrap().contains("후보 2개 중 2번째"));
    let click = choose(SnapPointer::at(view.anchor, Some(second)), &view);
    assert!(click == second);
    assert!(choose(click.next_candidate().unwrap(), &view) == first);
}

/// @brief 같은 위치의 다른 도체를 빠뜨리지 않고 기존 끝점·중심·교차점 순서를 유지한다.
#[test]
fn overlapping_coordinates_keep_their_own_anchors()
{
    let view = projection();
    let other = Anchor::Endpoint { id: FIRST, end: Endpoint::End };
    let arc = Anchor::ArcCenter { id: LINE };
    let mut input = SnapPointer::from(view.anchor);
    for anchor in [other, CONTACT, arc, CROSSING, other]
    {
        let hits = [arc, other, CONTACT, CROSSING].into_iter().map(|candidate| (CENTER, candidate));
        let picked = input.choose(&view, hits).unwrap();
        assert!(picked.anchor == Some(anchor));
        input = picked.next_candidate().unwrap();
    }
}

/// @brief 포인터를 움직이거나 투영·도체가 바뀌면 예전 선택을 자동으로 적용하지 않는다.
#[test]
fn changes_to_pointer_projection_and_identity_reset_selection()
{
    let mut view = projection();
    let first = choose(view.anchor.into(), &view);
    let second = choose(first.next_candidate().unwrap(), &view);
    let moved = SnapPointer::at(view.anchor + point(px(1.), px(0.)), Some(second));
    assert!(choose(moved, &view).anchor == Some(CROSSING));
    let same = SnapPointer::at(view.anchor, Some(second));
    let replaced = Anchor::Endpoint { id: LINE, end: Endpoint::End };
    let hits = [(END, replaced), (CENTER, CROSSING)];
    assert!(same.choose(&view, hits.into_iter()).unwrap().anchor == Some(CROSSING));
    let single = same.choose(&view, [(CENTER, CROSSING)].into_iter()).unwrap();
    assert!(single.next_candidate().is_none());
    assert!(single.cycle_hint().is_none());
    assert!(same.choose(&view, std::iter::empty()).is_none());
    view.scale = 36.;
    assert!(choose(same, &view).anchor == Some(CROSSING));
}

/// @brief 끝점을 놓을 때 새로 계산해도 같은 수직선 끝점을 사용하고 스냅 해제 뒤에는 자유 좌표를 따른다.
#[test]
fn release_revalidates_selected_endpoint_and_snap_switch()
{
    let layer = Uuid::from_u128(9);
    let drawing = Drawing::from_scene(&json!({
        "board": { "width": 30., "height": 10. },
        "shapes": [
            { "id": LINE, "kind": "line_path", "layer_id": layer, "width": 2.,
              "start": [4., 4.5], "end": [26., 5.5], "endpoint_mask": 3 },
            { "id": FIRST, "kind": "line_path", "layer_id": layer, "width": 0.2,
              "start": [16.25, 7.25], "end": [20.75, 7.25] },
            { "id": SECOND, "kind": "line_path", "layer_id": layer, "width": 0.2,
              "start": END, "end": [18.25, 9.] }
        ]
    }));
    let view = projection();
    let preview = |input, snapping| drawing.endpoint_preview(LINE, Endpoint::End, &view, input, snapping).unwrap();
    let first = preview(SnapPointer::from(view.anchor), true);
    assert_eq!(first.target, CENTER);
    let other = preview(first.cursor.next_candidate().unwrap(), true);
    let release = SnapPointer::at(view.anchor, Some(other.cursor));
    assert_eq!(preview(release, true).target, END);
    let free = preview(release, false);
    assert_eq!(free.target, view.center);
    assert!(free.cursor.anchor.is_none());
    assert!(free.cursor.next_candidate().is_none());
}

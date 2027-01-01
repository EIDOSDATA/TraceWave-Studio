//! @brief 작은 창 전환 경계와 선택 이동, 글자 확대 때의 입력 노출을 검사한다.

use super::{SidePanel, compact_width, sidebar_width, stacked_width};
use super::reveal::{FieldFrame, input_region, needs_reveal};
use super::tabs::TabVisit;
use gpui::{Bounds, point, px, size};

/// @brief 창의 테두리를 오갈 때 탭과 양쪽 패널의 반복 교체를 막는다.
#[test]
fn resizing_keeps_the_current_layout_inside_the_transition_band()
{
    let mut compact = false;
    for (width, expected) in [(1640., false), (1440., false), (1439., true),
        (1440., true), (1489., true), (1490., false), (1450., false), (1366., true)]
    {
        compact = compact_width(px(width), compact);
        assert_eq!(compact, expected, "창 너비 {width}");
    }
    assert!(stacked_width(px(669.)));
    assert!(!stacked_width(px(670.)));
}

/// @brief 확대를 켜도 두 열을 유지할 수 있는 가장 좁은 지점에서 도면 폭을 남긴다.
#[test]
fn side_panel_leaves_room_for_the_drawing()
{
    let ordinary = sidebar_width(px(1366.), false);
    assert!(ordinary > px(248.) && ordinary < px(250.));
    for width in [670., 960., 1366., 1489.]
    {
        let normal = sidebar_width(px(width), false);
        let large = sidebar_width(px(width), true);
        assert!(large > normal);
        assert!(px(width) - large - px(32.) >= px(360.));
    }
}

/// @brief 두 탭의 방향키만 처리하고 입력과 명령 단축키는 가로채지 않는다.
#[test]
fn tabs_leave_editing_keys_alone()
{
    use SidePanel::{Navigation, Properties};
    assert!(Navigation.destination("right", false) == Some(Properties));
    assert!(Properties.destination("left", false) == Some(Navigation));
    assert!(Properties.destination("home", false) == Some(Navigation));
    assert!(Navigation.destination("end", false) == Some(Properties));
    assert!(Properties.destination("escape", false).is_none());
    assert!(Navigation.destination("tab", false).is_none());
}

/// @brief 보조 키를 사용한 탐색과 편집 명령은 작은 창의 탭을 바꾸지 않는다.
#[test]
fn modified_navigation_keys_leave_the_selected_panel_unchanged()
{
    for panel in [SidePanel::Navigation, SidePanel::Properties]
    {
        for key in ["left", "right", "home", "end"]
        {
            assert!(panel.destination(key, true).is_none());
        }
    }
}

/// @brief 배율·창·도크 크기와 초점을 바꾼 순간에만 한 번씩 입력란을 다시 보인다.
#[test]
fn resizing_and_scaling_reveal_once_without_fighting_manual_scroll()
{
    let frame = FieldFrame
    {
        viewport: size(px(1366.), px(900.)),
        text: px(16.),
        work_area: Bounds::new(point(px(0.), px(110.)), size(px(1366.), px(700.))),
        feedback_height: None,
    };
    assert!(needs_reveal(None, frame, true));
    assert!(!needs_reveal(Some(frame), frame, true));
    assert!(needs_reveal(Some(frame), frame, false));
    for changed in [
        FieldFrame { text: px(20.), ..frame },
        FieldFrame { viewport: size(px(630.), px(900.)), ..frame },
        FieldFrame { work_area: Bounds::new(point(px(0.), px(110.)), size(px(1366.), px(560.))), ..frame },
    ]
    {
        assert!(needs_reveal(Some(frame), changed, true));
        assert!(!needs_reveal(Some(changed), changed, true));
    }
}

/// @brief F2 이름 교정 시 첫 오류와 줄 수 변화는 드러내고 같은 안내의 수동 스크롤은 유지한다.
#[test]
fn rename_feedback_is_revealed_with_the_focused_field_once_per_height()
{
    let field = Bounds::new(point(px(256.), px(834.)), size(px(339.), px(86.)));
    let frame = FieldFrame
    {
        viewport: size(px(1060.), px(1040.)),
        text: px(20.),
        work_area: Bounds::new(point(px(210.), px(444.)), size(px(1038.), px(504.))),
        feedback_height: None,
    };
    assert_eq!(input_region(&[]), None);
    assert_eq!(input_region(&[field]), Some((field, None)));
    let mut previous = frame;
    for height in [107., 76., 45., 76., 107.]
    {
        let error = Bounds::new(point(px(256.), px(936.)), size(px(339.), px(height)));
        let (region, feedback_height) = input_region(&[field, error]).unwrap();
        assert_eq!(region.top(), field.top());
        assert_eq!(region.bottom(), error.bottom());
        assert!(region.bottom() > frame.work_area.bottom());
        let next = FieldFrame { feedback_height, ..frame };
        assert!(needs_reveal(Some(previous), next, true));
        assert!(!needs_reveal(Some(next), next, true));
        previous = next;
    }
    assert!(needs_reveal(Some(previous), frame, true));
}

/// @brief 배치 방향만 바뀌면 같은 탭을 유지하고 화면을 떠났다 돌아왔을 때는 이전 경로를 폐기한다.
#[test]
fn only_continuously_visible_tabs_keep_their_identity()
{
    let mut visit = TabVisit::default();
    visit.update(false, true);
    let first = visit;
    for _ in 0..3
    {
        visit.update(true, true);
        assert_eq!(first.id(), visit.id());
    }
    visit.update(false, true);
    assert_ne!(first.id(), visit.id());
    let second = visit;
    visit.update(false, true);
    assert_ne!(first.id(), visit.id());
    assert_ne!(second.id(), visit.id());
}

/// @brief 편집 전과 종료 후의 탐색을 구분하고 가려진 속성에만 편집 상태를 안내한다.
#[test]
fn hidden_editor_is_identifiable_without_reusing_a_previous_tab()
{
    let mut visit = TabVisit::default();
    visit.update(false, false);
    let initial = visit;
    assert_eq!(initial.properties_title(SidePanel::Navigation), "속성");
    visit.update(true, true);
    assert_ne!(initial.id(), visit.id());
    assert_eq!(visit.properties_title(SidePanel::Navigation), "속성 편집 중");
    assert_eq!(visit.properties_title(SidePanel::Properties), "속성");
    let editing = visit;
    visit.update(true, false);
    assert_ne!(initial.id(), visit.id());
    assert_ne!(editing.id(), visit.id());
    assert_eq!(visit.properties_title(SidePanel::Navigation), "속성");
}

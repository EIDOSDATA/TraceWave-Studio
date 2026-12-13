//! @brief 작은 창 전환 경계와 선택 이동, 글자 확대 때의 입력 노출을 검사한다.

use super::{SidePanel, compact_width, sidebar_width, stacked_width};
use super::reveal::{FieldFrame, needs_reveal};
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
    assert!(Navigation.destination("right") == Some(Properties));
    assert!(Properties.destination("left") == Some(Navigation));
    assert!(Properties.destination("home") == Some(Navigation));
    assert!(Navigation.destination("end") == Some(Properties));
    assert!(Properties.destination("escape").is_none());
    assert!(Navigation.destination("tab").is_none());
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

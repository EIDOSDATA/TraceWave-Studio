//! @brief 두 표시 크기의 경로와 도구별 구분을 창 없이 검사한다.

use super::{Icon, Segment, edge, shape};
use gpui::{point, px};

const ICONS: [Icon; 12] = [
    Icon::Select, Icon::Line, Icon::Arc, Icon::Coordinates, Icon::Fit, Icon::ZoomIn,
    Icon::ZoomOut, Icon::Snap, Icon::Unit, Icon::Edit, Icon::Focus, Icon::Restore,
];

/// @brief 각 도구의 윤곽은 초점이나 선택 색상이 같아도 구별할 수 있어야 한다.
#[test]
fn every_tool_has_a_distinct_path()
{
    for (index, icon) in ICONS.iter().enumerate()
    {
        let path = icon.segments();
        assert!(matches!(path.first(), Some(Segment::Move(_, _))));
        assert!(path.iter().any(|segment| matches!(segment, Segment::Line(_, _))));
        for other in &ICONS[..index]
        {
            assert_ne!(path, other.segments(), "{icon:?} · {other:?}");
        }
    }
}

/// @brief 굵은 선의 바깥쪽에도 여백이 남도록 모든 제어점과 끝점을 확인한다.
#[test]
fn both_sizes_build_inside_the_canvas()
{
    for (large, expected) in [(false, 16.), (true, 24.)]
    {
        let side = edge(large);
        assert_eq!(side, expected);
        let inset = (side / 16. + 0.5) * 0.5;
        let coordinate = |value: f32|
        {
            assert!((inset..=side - inset).contains(&(value * side / 16.)));
        };
        for icon in ICONS
        {
            for segment in icon.segments()
            {
                match *segment
                {
                    Segment::Move(x, y) | Segment::Line(x, y) =>
                    {
                        coordinate(x);
                        coordinate(y);
                    }
                    Segment::Curve(ax, ay, bx, by, x, y) =>
                    {
                        for value in [ax, ay, bx, by, x, y]
                        {
                            coordinate(value);
                        }
                    }
                    Segment::Close => {}
                }
            }
            let path = shape(icon, point(px(21.5), px(42.75)), side);
            assert!(path.build().is_ok(), "{icon:?} · {side}");
        }
    }
}

/// @brief 직선과 곡선, 확대와 축소의 표시 차이를 명시적으로 보호한다.
#[test]
fn similar_tools_keep_visible_differences()
{
    let curved = |icon: Icon| icon.segments().iter().any(|segment| matches!(segment, Segment::Curve(..)));
    assert!(!curved(Icon::Line));
    assert!(curved(Icon::Arc));
    let plus = Icon::ZoomIn.segments();
    let minus = Icon::ZoomOut.segments();
    assert_eq!(plus.strip_prefix(minus), Some([Segment::Move(6.5, 4.), Segment::Line(6.5, 9.)].as_slice()));
}

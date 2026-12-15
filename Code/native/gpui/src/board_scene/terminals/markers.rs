//! @brief 확대나 가장자리 잘림에도 명시한 도체에서 표식의 지시선을 시작한다.

use super::{App, Bounds, INK, Pixels, Projection, WARNING, Window, px, rgb};
use crate::board_scene::Coordinate;
use crate::workspace::stroke;
use gpui::{Point, SharedString, TextAlign, TextRun, fill, point, size};

/// @brief 양 끝이 화면 밖이어도 화면을 지나는 선분만 잘라 그 중간을 반환한다.
fn midpoint(a: Point<Pixels>, b: Point<Pixels>, bounds: Bounds<Pixels>) -> Option<Point<Pixels>>
{
    let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
    for (start, end, min, max) in [(a.x, b.x, bounds.left(), bounds.right()), (a.y, b.y, bounds.top(), bounds.bottom())]
    {
        if start == end
        {
            if start < min || start > max
            {
                return None;
            }
            continue;
        }
        let first = (min - start) / (end - start);
        let last = (max - start) / (end - start);
        lo = lo.max(first.min(last));
        hi = hi.min(first.max(last));
        if hi < lo
        {
            return None;
        }
    }
    let ratio = (lo + hi) / 2.;
    Some(point(a.x + (b.x - a.x) * ratio, a.y + (b.y - a.y) * ratio))
}

/// @brief 원호와 다각형도 선분 순서상 가운데에 가장 가까운 가시 윤곽을 사용한다.
pub(super) fn anchor(vertices: &[Coordinate], projection: &Projection, bounds: Bounds<Pixels>) -> Option<Point<Pixels>>
{
    let middle = vertices.len().saturating_sub(2) / 2;
    vertices.windows(2).enumerate().filter_map(|(index, pair)|
    {
        let at = midpoint(projection.apply(pair[0]), projection.apply(pair[1]), bounds)?;
        Some((index.abs_diff(middle), at))
    }).min_by_key(|(distance, _)| *distance).map(|(_, at)| at)
}

/// @brief 신호는 위쪽, 반환은 아래쪽을 우선하며 경계에서 두 번호가 겹치면 가로로 피한다.
pub(super) fn position(at: Point<Pixels>, index: usize, bounds: Bounds<Pixels>,
    previous: Option<Point<Pixels>>) -> Option<Point<Pixels>>
{
    let direction = if index == 0 { -1. } else { 1. };
    for (dx, dy) in [
        (0., direction), (0., -direction), (1., 0.), (-1., 0.),
        (1., direction), (-1., direction), (1., -direction), (-1., -direction),
        (2., direction), (-2., direction), (2., -direction), (-2., -direction),
    ]
    {
        let center = at + point(px(dx * 26.), px(dy * 26.));
        if center.x < bounds.left() + px(12.) || center.x > bounds.right() - px(12.)
            || center.y < bounds.top() + px(12.) || center.y > bounds.bottom() - px(12.)
        {
            continue;
        }
        if let Some(other) = previous && (center.x - other.x).abs() < px(23.) && (center.y - other.y).abs() < px(23.)
        {
            continue;
        }
        return Some(center);
    }
    None
}

/// @brief 번호는 도체를 가리지 않게 띄우고 양단 중복은 느낌표 하나로 표시한다.
pub(super) fn paint(anchors: [Option<Point<Pixels>>; 2], duplicate: bool, bounds: Bounds<Pixels>,
    window: &mut Window, cx: &mut App)
{
    let mut previous = None;
    for (index, anchor) in anchors.into_iter().enumerate()
    {
        let Some(at) = anchor else
        {
            continue;
        };
        let Some(center) = position(at, index, bounds, previous) else
        {
            continue;
        };
        previous = Some(center);
        let color = if duplicate { WARNING } else { INK[index] };
        let digit = if duplicate { "!" } else { ["1", "2"][index] };
        stroke(window, [at, center].into_iter(), px(1.5), rgb(color).into());
        for (radius, tint) in [(11., 0xffffff), (10., color)]
        {
            let origin = center - point(px(radius), px(radius));
            let diameter = px(radius * 2.);
            let badge = fill(Bounds::new(origin, size(diameter, diameter)), rgb(tint));
            window.paint_quad(badge.corner_radii(px(radius)));
        }
        let run = TextRun
        {
            len: digit.len(), font: window.text_style().font(), color: rgb(0xffffff).into(),
            background_color: None, underline: None, strikethrough: None,
        };
        let line = window.text_system().shape_line(SharedString::from(digit), px(13.), &[run], None);
        let height = line.ascent + line.descent;
        let _ = line.paint(center - point(line.width() / 2., height / 2.), height, TextAlign::Left, None, window, cx);
    }
}

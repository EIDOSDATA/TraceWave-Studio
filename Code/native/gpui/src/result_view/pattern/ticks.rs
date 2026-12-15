//! @brief 극좌표의 눈금 숫자가 기록점이나 곡선을 덮지 않도록 30도 눈금 사이에서 자리를 고른다.

use super::chart::PolarGrid;
use gpui::{Pixels, Point, point, px};

type Segment = (Point<Pixels>, Point<Pixels>);

/// @brief 선분에 가장 가까운 점을 글자 폭과 높이에 맞춰 환산한다. 한 점짜리 선분도 검사한다.
fn clear(center: Point<Pixels>, (a, b): Segment, width: f64) -> bool
{
    let relative = |p: Point<Pixels>|
    {
        (f64::from(p.x - center.x) / width, f64::from(p.y - center.y) / 10.)
    };
    let (x, y) = relative(a);
    let (end_x, end_y) = relative(b);
    let (dx, dy) = (end_x - x, end_y - y);
    let length_squared = dx * dx + dy * dy;
    let t = if length_squared > 0.
    {
        (-(x * dx + y * dy) / length_squared).clamp(0., 1.)
    }
    else
    {
        0.
    };
    (x + t * dx).hypot(y + t * dy) > 1.
}

/// @brief 기본 방향부터 찾아 네 숫자를 한 줄로 정렬한다. 전부 겹칠 때만 눈금별로 나눠 놓는다.
pub(super) fn positions(
    grid: &PolarGrid, segments: &[Segment], decibels: bool,
) -> [(f64, Point<Pixels>); 4]
{
    let width = if decibels
    {
        21.
    }
    else
    {
        16.
    };
    let angles = [45., 15., 75., -45., -15., -75., 135., 165., 105., -135., -165., -105.];
    let labels = |angle: f64|
    {
        [0.25, 0.5, 0.75, 1.].map(|ring|
        {
            if ring == 1.
            {
                return (ring, grid.outside(angle));
            }
            let offset = if angle.abs() < 90.
            {
                -8.
            }
            else
            {
                8.
            };
            (ring, grid.at(angle, ring) + point(px(0.), px(offset)))
        })
    };
    let available = |p| segments.iter().all(|&segment| clear(p, segment, width));
    let mut result = labels(angles[0]);
    let mut placed = [false; 4];
    for angle in angles
    {
        let candidates = labels(angle);
        let free = candidates.map(|(_, p)| available(p));
        if free.iter().all(|ok| *ok)
        {
            return candidates;
        }
        for i in 0..4
        {
            if !placed[i] && free[i]
            {
                result[i] = candidates[i];
                placed[i] = true;
            }
        }
    }
    result
}

#[cfg(test)]
mod tests
{
    use super::*;
    use gpui::{Bounds, size};

    /// @brief 양 끝이 멀리 있어도 숫자를 가로지르는 선은 피하고 반경 값은 보존한다.
    #[test]
    fn avoids_segments_and_keeps_the_scale()
    {
        let grid = PolarGrid::new(Bounds::new(point(px(0.), px(0.)), size(px(352.), px(352.))));
        let original = positions(&grid, &[], false);
        let center = original[2].1;
        let half = point(px(24.), px(0.));
        let line = (center - half, center + half);
        assert!(!clear(center, line, 16.));
        let moved = positions(&grid, &[line], false);
        assert_eq!(moved.map(|(ring, _)| ring), [0.25, 0.5, 0.75, 1.]);
        assert!(moved.iter().all(|(_, p)| clear(*p, line, 16.)));
        assert!(!clear(center, (center, center), 21.));
    }
}

//! @brief 원본 경계 안의 절단 사각형을 현재 정투영과 같은 좌표로 투영한다.

use super::{Envelope, Plane};
use crate::orbit::{Camera, Frame, Vertex};
use gpui::{PathBuilder, Window, point, px, rgb};

/// @brief 작은 몸체를 맞출 때 창 밖으로 벗어나는 긴 안내선은 화면 안쪽 구간으로 한정한다.
fn visible(a: Vertex, b: Vertex, bounds: [f64; 4]) -> Option<([f64; 2], [f64; 2])>
{
    let [left, top, right, bottom] = bounds;
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let (mut first, mut last) = (0_f64, 1_f64);
    for (origin, delta, low, high) in [(a.x, dx, left, right), (a.y, dy, top, bottom)]
    {
        if !origin.is_finite() || !delta.is_finite()
        {
            return None;
        }
        if delta == 0.
        {
            if !(low..=high).contains(&origin)
            {
                return None;
            }
            continue;
        }
        let u = (low - origin) / delta;
        let v = (high - origin) / delta;
        first = first.max(u.min(v));
        last = last.min(u.max(v));
    }
    (first < last).then_some(([a.x + dx * first, a.y + dy * first], [dx * (last - first), dy * (last - first)]))
}

impl Plane
{
    /// @brief 안내선의 네 모서리는 고정한 한 좌표와 나머지 두 축의 실제 상·하한으로만 구성한다.
    fn corners(self, envelope: Envelope) -> [[f64; 3]; 4]
    {
        let normal = self.axis.index();
        let u = (normal + 1) % 3;
        let v = (normal + 2) % 3;
        [(false, false), (true, false), (true, true), (false, true)].map(|(right, top)|
        {
            let mut point = envelope.low;
            point[normal] = self.position;
            if right
            {
                point[u] = envelope.high[u];
            }
            if top
            {
                point[v] = envelope.high[v];
            }
            point
        })
    }

    /// @brief 선택 맞춤 시에도 지침선의 물리 범위는 유지하고 카메라와 화면의 배율만 바꾼다.
    pub(in crate::orbit) fn paint_guide(
        self, model: Envelope, view: Envelope, camera: Camera, frame: &Frame, window: &mut Window,
    )
    {
        let project = camera.projector(frame.bounds, camera.fit(view, frame.bounds));
        let corners = self.corners(model).map(|vertex| project(&vertex));
        let mut outline = PathBuilder::stroke(px(1.6));
        for index in 0..4
        {
            let a = corners[index];
            let b = corners[(index + 1) % 4];
            let bounds = frame.bounds;
            let region = [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()].map(f64::from);
            let Some(([x, y], [dx, dy])) = visible(a, b, region) else
            {
                continue;
            };
            let length = dx.hypot(dy);
            if length == 0. || !length.is_finite()
            {
                continue;
            }
            let at = |distance: f64|
            {
                let t = distance / length;
                point(px((x + dx * t) as f32), px((y + dy * t) as f32))
            };
            for i in 0..((length / 11.).ceil() as u32).min(4096)
            {
                let start = f64::from(i) * 11.;
                outline.move_to(at(start));
                outline.line_to(at((start + 7.).min(length)));
            }
        }
        if let Ok(path) = outline.build()
        {
            window.paint_path(path, rgb(0x1464ce));
        }
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use super::super::Axis;

    /// @brief 긴 선의 양끝이 모두 창 밖인 경우에도 화면에 걸친 구간만 그린다.
    #[test]
    fn guide_dashes_are_bounded_by_the_viewport()
    {
        let a = Vertex { x: -100., y: 2., depth: 0. };
        let b = Vertex { x: 300., ..a };
        let rect = [0., 0., 100., 100.];
        assert_eq!(visible(a, b, rect), Some(([0., 2.], [100., 0.])));
        assert!(visible(a, Vertex { x: -1., ..a }, rect).is_none());
    }

    /// @brief 기판의 음수 Z와 작은 좌표 쪽도 같은 물리 위치를 사용한다.
    #[test]
    fn guide_is_the_physical_box_intersection()
    {
        let bounds = Envelope::from_vertices([[0., 0., -0.035], [30., 10., 1.035]].iter());
        for (axis, position) in [(Axis::X, 17.), (Axis::Y, 5.), (Axis::Z, 1.01)]
        {
            let plane = Plane { axis, position, keep_high: false };
            let corners = plane.corners(bounds);
            assert_eq!(corners, Plane { keep_high: true, ..plane }.corners(bounds));
            for point in corners
            {
                assert_eq!(point[axis.index()], position);
                for (i, value) in point.into_iter().enumerate()
                {
                    assert!(i == axis.index() || value == bounds.low[i] || value == bounds.high[i]);
                }
            }
        }
    }

    /// @brief 한 점과 모서리만 남은 접촉은 선택할 수 없고 같은 평면의 삼각형은 유지한다.
    #[test]
    fn only_faces_are_selectable()
    {
        let cut = Plane { axis: Axis::Z, position: 0., keep_high: true };
        let a = [0., 0., 0.];
        let b = [1., 0., 0.];
        let c = [0., 1., -1.];
        assert!(!cut.retains([a, b, c]));
        assert!(!cut.retains([a, [1., 0., -1.], c]));
        assert!(cut.retains([a, b, [0., 1., 0.]]));
        assert!(cut.retains([a, c, [1., 0., 1.]]));
    }
}

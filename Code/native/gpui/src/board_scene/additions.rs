//! @brief 생성한 도체의 실제 외접 범위에만 모서리 표시를 그린다. 원래 도체의 색과 윤곽은 바꾸지 않는다.

use super::{Coordinate, Drawing, Projection, identifier, stroke};
use gpui::{Window, point, px, rgb};
use serde_json::Value;
use std::collections::BTreeSet;

/// @brief 기준 장면과 중복되는 ID를 제외하고 도체별 구멍과 선폭을 포함한 외접 사각형을 구한다.
pub(super) fn bounds(before: &Drawing, after: &Drawing, generated: &[Value]) -> Vec<[Coordinate; 2]>
{
    let ids = generated.iter().filter_map(identifier).collect::<BTreeSet<_>>();
    ids.into_iter().filter(|id| !before.entities.contains(id)).filter_map(|id|
    {
        let mut extent: Option<[Coordinate; 2]> = None;
        for outline in after.outlines.iter().filter(|outline| outline.entity == Some(id))
        {
            let radius = outline.width_mm * 0.5;
            for &vertex in &outline.vertices
            {
                let [low, high] = extent.get_or_insert([vertex, vertex]);
                for axis in 0..2
                {
                    low[axis] = low[axis].min(vertex[axis] - radius);
                    high[axis] = high[axis].max(vertex[axis] + radius);
                }
            }
        }
        extent
    }).collect()
}

/// @brief 새 도체의 실제 선과 혼동하지 않도록 화면 좌표에서 바깥쪽으로 네 모서리만 표시한다.
pub(super) fn paint(window: &mut Window, projection: &Projection, markers: &[[Coordinate; 2]])
{
    for &[low, high] in markers
    {
        let low = projection.apply(low);
        let high = projection.apply(high);
        let width = (high.x - low.x + px(8.)) * 0.35;
        let height = (low.y - high.y + px(8.)) * 0.35;
        for (x, dx) in [(low.x, -1.0), (high.x, 1.0)]
        {
            for (y, dy) in [(low.y, 1.0), (high.y, -1.0)]
            {
                let tip = point(x + px(4.) * dx, y + px(4.) * dy);
                let corners = [
                    point(tip.x - width.min(px(9.)) * dx, tip.y),
                    tip,
                    point(tip.x, tip.y - height.min(px(9.)) * dy),
                ];
                stroke(window, corners.into_iter(), px(4.), rgb(0xffffff).into());
                stroke(window, corners.into_iter(), px(2.), rgb(0x005d70).into());
            }
        }
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;
    use uuid::Uuid;

    /// @brief 기판 원점이나 기존 도체를 포함하지 않고 중복·누락된 생성 ID를 건너뛴다.
    #[test]
    fn added_marker_uses_only_new_geometry()
    {
        let old = Uuid::from_u128(10);
        let new = Uuid::from_u128(11);
        let original = json!({"id":old, "kind":"planar_region","outer":[[0,0],[1,0],[1,1]],"holes":[]});
        let candidate = json!({"id":new,"kind":"planar_region","outer":[[2,1],[3.5,1],[3.5,4],[2,4]],"holes":[]});
        let before = Drawing::from_scene(&json!({"shapes":[original]}));
        let after = Drawing::from_scene(&json!({"shapes":[original,candidate]}));
        let ids = [json!(old), json!(new), json!(new), json!(Uuid::from_u128(12)), Value::Null];
        assert_eq!(bounds(&before, &after, &ids), vec![[[2., 1.], [3.5, 4.]]]);
        assert!(bounds(&after, &before, &ids).is_empty());
    }
}

//! @brief 종이 좌표에서 원형 기판 외곽과 치수 문자의 간섭을 검사한다.

use super::{Area, Point, geometry::CLEARANCE};

/// @brief 모델 배율과 반전을 반영한 기판 중심과 종이 위 반지름이다.
#[derive(Clone, Copy)]
pub(in crate::project::drawing::annotations) struct Rim
{
    center: Point,
    radius: f64,
}

impl Rim
{
    /// @brief 종이 위의 중심 좌표와 반지름은 모두 mm 단위다.
    pub(in crate::project::drawing::annotations) fn new(center: Point, radius: f64) -> Self
    {
        Self { center, radius }
    }

    /// @brief 문자 상자와 중심의 최소·최대 거리가 원주 여유 구간과 겹칠 때만 간섭으로 본다.
    pub(super) fn crosses(self, [left, bottom, right, top]: Area) -> bool
    {
        let [x, y] = self.center;
        let nearest = (x - x.clamp(left, right)).hypot(y - y.clamp(bottom, top));
        let dx = (left - x).abs().max((right - x).abs());
        let dy = (bottom - y).abs().max((top - y).abs());
        nearest <= self.radius + CLEARANCE && dx.hypot(dy) >= self.radius - CLEARANCE
    }
}

//! @brief 같은 층의 유한 선분 내부가 한 점에서 만날 때만 위치 후보를 만든다.

use super::{Anchor, Coordinate, Curve, Uuid};

#[cfg(test)]
mod tests;

/// @brief 끝점에 대한 상대 좌표로 평행 여부와 두 선분의 교차 비율을 구한다.
fn difference(a: Coordinate, b: Coordinate) -> Coordinate
{
    [a[0] - b[0], a[1] - b[1]]
}

/// @brief 평면 벡터 두 개가 이루는 부호 있는 평행사변형 넓이다.
fn cross(a: Coordinate, b: Coordinate) -> f64
{
    a[0] * b[1] - a[1] * b[0]
}

/// @brief 포인터 반경에 닿을 수 있는 선분만 임시로 보관한다.
pub(super) struct Segment
{
    id: Uuid,
    start: Coordinate,
    end: Coordinate,
    direction: Coordinate,
    length: f64,
}

impl Segment
{
    /// @brief 축별 범위와 직선까지의 거리로 먼 선분을 쌍 비교 전에 제외한다.
    pub(super) fn near(id: Uuid, curve: Curve, pointer: Coordinate, radius: f64) -> Option<Self>
    {
        let Curve::Line([start, end]) = curve else
        {
            return None;
        };
        for axis in 0..2
        {
            if pointer[axis] < start[axis].min(end[axis]) - radius
                || pointer[axis] > start[axis].max(end[axis]) + radius
            {
                return None;
            }
        }
        let direction = difference(end, start);
        let length = direction[0].hypot(direction[1]);
        if !length.is_finite() || length == 0.0
            || cross(difference(pointer, start), direction).abs() > radius * length
        {
            return None;
        }
        Some(Self { id, start, end, direction, length })
    }

    /// @brief 반올림으로 끝점 접촉이 내부 교차가 되지 않도록 두 끝이 직선 양편에 있는지 직접 확인한다.
    fn separates(&self, other: &Self) -> bool
    {
        let side = |point|
        {
            let offset = difference(point, self.start);
            let area = cross(self.direction, offset);
            let scale = (self.direction[0] * offset[1]).abs() + (self.direction[1] * offset[0]).abs();
            if area.abs() <= 32. * f64::EPSILON * scale
            {
                return 0.;
            }
            area.signum()
        };
        side(other.start) * side(other.end) < 0.
    }

    /// @brief 평행·겹침과 연장선은 버리고, 끝에 닿는 경우는 기존 끝점 후보에 맡긴다.
    fn crossing(&self, other: &Self) -> Option<(Coordinate, Anchor)>
    {
        let determinant = cross(self.direction, other.direction);
        if determinant.abs() <= 32. * f64::EPSILON * self.length * other.length
            || !self.separates(other) || !other.separates(self)
        {
            return None;
        }
        let offset = difference(other.start, self.start);
        let t = cross(offset, other.direction) / determinant;
        if !(0. < t && t < 1.)
        {
            return None;
        }
        let position = [
            self.start[0] + t * self.direction[0],
            self.start[1] + t * self.direction[1],
        ];
        Some((position, Anchor::Intersection { first: self.id, second: other.id }))
    }
}

/// @brief 도체 식별자 순서로 각 쌍을 한 번만 살펴보고 교차점 목록은 따로 저장하지 않는다.
pub(super) fn crossings(segments: &[Segment]) -> impl Iterator<Item = (Coordinate, Anchor)>
{
    segments.iter().enumerate().flat_map(|(index, segment)|
    {
        segments[index + 1..].iter().filter_map(move |other| segment.crossing(other))
    })
}

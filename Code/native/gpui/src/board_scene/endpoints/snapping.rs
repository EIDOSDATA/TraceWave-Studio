//! @brief 새 도형과 기존 끝점이 같은 기판 좌표와 스냅 우선순위를 사용한다.

use super::{Coordinate, Curve, Drawing, Endpoint, HIT_DIP, Projection, distance, pointer_distance};
use gpui::{Pixels, Point};
use uuid::Uuid;

mod candidates;
mod intersection;
mod marker;
#[cfg(test)]
mod tests;

pub(crate) use candidates::SnapPointer;

/// @brief 원호 중심과 선분 교차점, 격자는 위치만 제공한다. 전기적 연결이나 구속을 뜻하지 않는다.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Anchor
{
    Endpoint { id: Uuid, end: Endpoint },
    Midpoint { id: Uuid },
    ArcCenter { id: Uuid },
    Intersection { first: Uuid, second: Uuid },
    Grid,
}

impl Anchor
{
    /// @brief 같은 거리에 여러 후보가 있으면 기존 구속을 만들 수 있는 점을 먼저 표시한다.
    fn priority(self) -> u8
    {
        match self
        {
            Self::Endpoint { .. } | Self::Midpoint { .. } => 0,
            Self::ArcCenter { .. } => 1,
            Self::Intersection { .. } => 2,
            Self::Grid => 3,
        }
    }
}

/// @brief 위치 스냅과 그리기 구속은 별도로 켜고 끈다.
#[derive(Clone, Copy)]
pub(crate) struct SnapTargets
{
    pub(crate) snapping: bool,
    pub(crate) constraints: bool,
}

/// @brief 미리보기와 확정에 쓸 좌표와 그 근거를 함께 전달한다.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct PickedPoint
{
    pub(crate) position: Coordinate,
    pub(crate) anchor: Option<Anchor>,
    cycle: Option<candidates::Cycle>,
}

impl PickedPoint
{
    /// @brief 스냅하지 않은 좌표에는 도형과의 관계를 붙이지 않는다.
    pub(crate) fn free(position: Coordinate) -> Self
    {
        Self { position, anchor: None, cycle: None }
    }

    /// @brief 좁은 도면의 축별 안내와 전체 문장에서 같은 정밀도와 단위를 사용한다.
    pub(crate) fn axis_labels(self, unit: tracewave_core::LengthDisplayUnit) -> [String; 2]
    {
        let [x, y] = self.position.map(|value| crate::core_display::drawing_length(unit.from_mm(value), 6));
        let (symbol, _) = crate::core_display::unit_caption(unit);
        [format!("X {x} {symbol}"), format!("Y {y} {symbol}")]
    }

    /// @brief 화면에 표시하는 값만 현재 길이 단위로 변환한다.
    pub(crate) fn description(self, unit: tracewave_core::LengthDisplayUnit) -> String
    {
        let [x, y] = self.axis_labels(unit);
        let anchor = match self.anchor
        {
            Some(Anchor::Endpoint { .. }) => "같은 층 끝점 스냅",
            Some(Anchor::Midpoint { .. }) => "같은 층 선분 중점",
            Some(Anchor::ArcCenter { .. }) => "같은 층 원호 중심",
            Some(Anchor::Intersection { .. }) => "같은 층 선분 교차점",
            Some(Anchor::Grid) => "격자 스냅",
            None => "자유 위치",
        };
        format!("{anchor} · {x} · {y}")
    }
}

impl Curve
{
    /// @brief 끝점 이외에 선분은 구속용 중점을, 원호는 저장한 중심을 제공한다.
    fn extra_anchor(self, id: Uuid, targets: SnapTargets) -> Option<(Coordinate, Anchor)>
    {
        match self
        {
            Self::Line([a, b]) if targets.constraints =>
            {
                Some(([a[0].midpoint(b[0]), a[1].midpoint(b[1])], Anchor::Midpoint { id }))
            }
            Self::Arc { center, .. } if targets.snapping => Some((center, Anchor::ArcCenter { id })),
            _ => None,
        }
    }
}

impl Drawing
{
    /// @brief 허용 반경 안에서 가까운 도형을 찾는다. 같은 거리에서는 끝점과 중점, 중심, 교차점 순으로 고른다.
    pub(crate) fn pick_point(
        &self, projection: &Projection, input: impl Into<SnapPointer>, targets: SnapTargets,
        layer: Option<Uuid>, excluded: Option<Uuid>, mut permitted: impl FnMut(Coordinate) -> bool,
    ) -> PickedPoint
    {
        let input = input.into();
        let position = input.position;
        let pointer = projection.model(position);
        let mut nearby = |candidate| pointer_distance(projection.apply(candidate), position) <= HIT_DIP && permitted(candidate);
        if let Some(layer) = layer.filter(|_| targets.snapping || targets.constraints)
        {
            let paths = self.paths.iter().filter(|(id, path)| Some(**id) != excluded && path.layer == Some(layer));
            let mut segments = Vec::new();
            if targets.snapping
            {
                // @brief 화면 좌표의 반올림 여유를 두고 추린 뒤 실제 8 DIP 판정은 다른 후보와 공유한다.
                let radius = (HIT_DIP + 0.01) / projection.scale;
                segments.extend(paths.clone().filter_map(|(&id, path)|
                {
                    intersection::Segment::near(id, path.curve, pointer, radius)
                }));
            }
            let candidates = paths
                .flat_map(|(&id, path)|
                {
                    Endpoint::BOTH.into_iter().zip(path.curve.endpoints())
                        .map(move |(end, point)| (point, Anchor::Endpoint { id, end }))
                        .chain(path.curve.extra_anchor(id, targets))
                })
                .chain(intersection::crossings(&segments))
                .filter(|(candidate, _)| nearby(*candidate));
            if let Some(picked) = input.choose(projection, candidates)
            {
                return picked;
            }
        }
        if targets.snapping
        {
            let grid = projection.grid_step();
            let rounded = pointer.map(|coordinate| (coordinate / grid).round() * grid);
            if nearby(rounded)
            {
                return PickedPoint { position: rounded, anchor: Some(Anchor::Grid), cycle: None };
            }
        }
        PickedPoint::free(pointer)
    }
}

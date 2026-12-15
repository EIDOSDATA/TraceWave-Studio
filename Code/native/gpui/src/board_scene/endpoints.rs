//! @brief 공통 기판 투영에서 선·원호 끝점의 선택, 스냅과 편집 미리보기를 다룬다.

use gpui::{Bounds, Pixels, Point, Window, fill, point, px, rgb, size};
use serde_json::Value;
use uuid::Uuid;

use super::{Coordinate, Drawing, Projection, arc, identifier, scalar, stroke, xy};

const HIT_DIP: f64 = 8.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Endpoint
{
    Start,
    End,
}

impl Endpoint
{
    const BOTH: [Self; 2] = [Self::Start, Self::End];

    pub(crate) fn key(self) -> &'static str
    {
        match self
        {
            Self::Start => "start",
            Self::End => "end",
        }
    }

    pub(crate) fn label(self) -> &'static str
    {
        match self
        {
            Self::Start => "시작점",
            Self::End => "끝점",
        }
    }

    fn index(self) -> usize
    {
        self as usize
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Curve
{
    Line([Coordinate; 2]),
    Arc { center: Coordinate, radius: f64, start: f64, sweep: f64 },
}

impl Curve
{
    pub(super) fn from_row(row: &Value) -> Option<Self>
    {
        match row["kind"].as_str()?
        {
            "line_path" => Some(Self::Line([xy(&row["start"])?, xy(&row["end"])?])),
            "arc_path" => Some(Self::Arc {
                center: xy(&row["center"])?,
                radius: scalar(&row["radius"])?,
                start: scalar(&row["start_angle"])?,
                sweep: scalar(&row["sweep_angle"])?,
            }),
            _ => None,
        }
    }

    fn circle_point(center: Coordinate, radius: f64, angle: f64) -> Coordinate
    {
        let (sin, cos) = angle.to_radians().sin_cos();
        [center[0] + radius * cos, center[1] + radius * sin]
    }

    /// @brief 중심·시작점·끝 방향으로 먼저 정한 반지름의 원호를 구성한다.
    pub(crate) fn from_arc_points(center: Coordinate, start: Coordinate, end: Coordinate, clockwise: bool) -> Option<Self>
    {
        let radius = distance(center, start);
        let heading = |point: Coordinate| (point[1] - center[1]).atan2(point[0] - center[0]).to_degrees();
        if radius <= 1e-9 || distance(center, end) <= 1e-9
        {
            return None;
        }
        let start = heading(start);
        let turn = (heading(end) - start).rem_euclid(360.0);
        if turn <= 1e-10 || turn >= 360.0 - 1e-10
        {
            return None;
        }
        let sweep = if clockwise { turn - 360.0 } else { turn };
        Some(Self::Arc { center, radius, start, sweep })
    }

    pub(crate) fn endpoints(self) -> [Coordinate; 2]
    {
        match self
        {
            Self::Line(ends) => ends,
            Self::Arc { center, radius, start, sweep } =>
                [Self::circle_point(center, radius, start), Self::circle_point(center, radius, start + sweep)],
        }
    }

    pub(crate) fn vertices(self) -> Vec<Coordinate>
    {
        match self
        {
            Self::Line(ends) => ends.to_vec(),
            Self::Arc { center, radius, start, sweep } => arc(center, radius, start, sweep),
        }
    }

    fn contains_candidate(self, candidate: Coordinate) -> bool
    {
        match self
        {
            Self::Line(_) => true,
            Self::Arc { center, radius, .. } => (distance(center, candidate) - radius).abs() <= radius.abs() * 1e-10,
        }
    }

    fn moved(self, end: Endpoint, target: Coordinate) -> Option<Self>
    {
        match self
        {
            Self::Line(mut ends) =>
            {
                ends[end.index()] = target;
                (distance(ends[0], ends[1]) > 1e-9).then_some(Self::Line(ends))
            }
            Self::Arc { center, radius, start, sweep } =>
            {
                let [x, y] = [target[0] - center[0], target[1] - center[1]];
                if x.hypot(y) <= 1e-9
                {
                    return None;
                }
                let direction = y.atan2(x).to_degrees();
                let (start, stop) = match end
                {
                    Endpoint::Start => (direction, start + sweep),
                    Endpoint::End => (start, direction),
                };
                let turn = (stop - start).rem_euclid(360.0);
                if turn <= 1e-10 || turn >= 360.0 - 1e-10
                {
                    return None;
                }
                let sweep = if sweep > 0.0 { turn } else { turn - 360.0 };
                Some(Self::Arc { center, radius, start, sweep })
            }
        }
    }
}

pub(super) struct Path
{
    curve: Curve,
    layer: Option<Uuid>,
    editable: u8,
}

impl Path
{
    pub(super) fn from_row(row: &Value) -> Option<Self>
    {
        Some(Self {
            curve: Curve::from_row(row)?,
            layer: identifier(&row["layer_id"]),
            editable: row["endpoint_mask"].as_u64().unwrap_or_default() as u8,
        })
    }

    fn permits(&self, end: Endpoint) -> bool
    {
        self.editable & (1 << end.index()) != 0
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Snap
{
    Endpoint,
    Midpoint,
    Grid,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Anchor
{
    Endpoint { id: Uuid, end: Endpoint },
    Midpoint { id: Uuid },
}

pub(crate) struct SnapTargets
{
    pub(crate) endpoints: bool,
    pub(crate) midpoints: bool,
    pub(crate) grid: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct PickedPoint
{
    pub(crate) position: Coordinate,
    pub(crate) anchor: Option<Anchor>,
    snap: Option<Snap>,
}

impl PickedPoint
{
    pub(crate) fn free(position: Coordinate) -> Self
    {
        Self { position, anchor: None, snap: None }
    }

    /// @brief 확정 좌표의 내부 단위는 유지하고 화면 표시 숫자만 현재 도면 단위로 변환한다.
    fn description(self, unit: tracewave_core::LengthDisplayUnit) -> String
    {
        let [x, y] = self.position.map(|value| unit.from_mm(value));
        let (symbol, _) = crate::core_display::unit_caption(unit);
        let anchor = match self.snap
        {
            Some(Snap::Endpoint) => "같은 층 끝점 스냅",
            Some(Snap::Midpoint) => "같은 층 선분 중점",
            Some(Snap::Grid) => "격자 스냅",
            None => "자유 위치",
        };
        format!("{anchor} · X {x:.6} {symbol} · Y {y:.6} {symbol}")
    }

    pub(crate) fn paint(self, window: &mut Window, projection: &Projection)
    {
        let center = projection.apply(self.position);
        let offset = |x, y| center + point(px(x), px(y));
        let color = rgb(0x057e71).into();
        match self.snap
        {
            Some(Snap::Endpoint | Snap::Midpoint) => stroke(window, [offset(-8., 0.), offset(0., -8.), offset(8., 0.),
                offset(0., 8.), offset(-8., 0.)].into_iter(), px(2.), color),
            Some(Snap::Grid) =>
            {
                stroke(window, [offset(-8., 0.), offset(8., 0.)].into_iter(), px(2.), color);
                stroke(window, [offset(0., -8.), offset(0., 8.)].into_iter(), px(2.), color);
            }
            None => {}
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct EndpointPreview
{
    pub(crate) target: Coordinate,
    curve: Curve,
    cursor: PickedPoint,
}

impl EndpointPreview
{
    /// @brief 원호 반지름을 유지하도록 투영한 실제 끝점과 스냅 종류를 알린다.
    pub(crate) fn description(self, unit: tracewave_core::LengthDisplayUnit) -> String
    {
        self.cursor.description(unit)
    }
}

impl Drawing
{
    /// @brief 선택된 도체에 편집할 수 있는 끝점이 있는지 확인한다.
    pub(crate) fn has_editable_endpoint(&self, id: Uuid) -> bool
    {
        self.paths.get(&id).is_some_and(|path| Endpoint::BOTH.into_iter().any(|end| path.permits(end)))
    }

    /// @brief 선택된 도체의 편집 가능한 손잡이 중 포인터에 가장 가까운 끝을 찾는다.
    pub(crate) fn endpoint_at(&self, id: Uuid, projection: &Projection, position: Point<Pixels>) -> Option<Endpoint>
    {
        let path = self.paths.get(&id)?;
        let ends = path.curve.endpoints();
        Endpoint::BOTH.into_iter().filter(|end| path.permits(*end))
            .map(|end| (end, pointer_distance(projection.apply(ends[end.index()]), position)))
            .filter(|(_, distance)| *distance <= HIT_DIP)
            .min_by(|(_, a), (_, b)| a.total_cmp(b)).map(|(end, _)| end)
    }

    /// @brief 보이는 같은 층의 정확한 끝점, 표시 격자, 자유 좌표 순서로 후보를 찾는다.
    pub(crate) fn endpoint_preview(
        &self, id: Uuid, end: Endpoint, projection: &Projection, position: Point<Pixels>, snapping: bool,
    ) -> Option<EndpointPreview>
    {
        let path = self.paths.get(&id)?;
        if !path.permits(end)
        {
            return None;
        }
        let targets = SnapTargets { endpoints: snapping, midpoints: false, grid: snapping };
        let mut cursor = self.pick_point(projection, position, targets, path.layer, Some(id),
            |point| path.curve.contains_candidate(point));
        let curve = path.curve.moved(end, cursor.position)?;
        let target = curve.endpoints()[end.index()];
        cursor.position = target;
        (distance(path.curve.endpoints()[end.index()], target) > 1e-9).then_some(EndpointPreview { target, curve, cursor })
    }

    /// @brief 그리기와 끝점 편집에서 같은 화면 좌표와 스냅 우선순위를 사용한다.
    pub(crate) fn pick_point(
        &self, projection: &Projection, position: Point<Pixels>, targets: SnapTargets,
        layer: Option<Uuid>, excluded: Option<Uuid>, permitted: impl Fn(Coordinate) -> bool,
    ) -> PickedPoint
    {
        let pointer = projection.model(position);
        let nearby = |candidate| permitted(candidate) && pointer_distance(projection.apply(candidate), position) <= HIT_DIP;
        if let Some(layer) = layer.filter(|_| targets.endpoints || targets.midpoints)
        {
            let nearest = self.paths.iter().filter(|(id, path)| Some(**id) != excluded && path.layer == Some(layer))
                .flat_map(|(&id, path)| {
                    let ends = Endpoint::BOTH.into_iter().zip(path.curve.endpoints()).filter(|_| targets.endpoints)
                        .map(move |(end, point)| (point, Anchor::Endpoint { id, end }, Snap::Endpoint));
                    let middle = match (path.curve, targets.midpoints)
                    {
                        (Curve::Line([a, b]), true) =>
                            Some(([a[0].midpoint(b[0]), a[1].midpoint(b[1])], Anchor::Midpoint { id }, Snap::Midpoint)),
                        _ => None,
                    };
                    ends.chain(middle)
                })
                .filter(|(candidate, _, _)| nearby(*candidate))
                .min_by(|(a, _, _), (b, _, _)| distance(*a, pointer).total_cmp(&distance(*b, pointer)));
            if let Some((position, anchor, snap)) = nearest
            {
                return PickedPoint { position, anchor: Some(anchor), snap: Some(snap) };
            }
        }
        if targets.grid
        {
            let grid = projection.grid_step();
            let rounded = pointer.map(|coordinate| (coordinate / grid).round() * grid);
            if nearby(rounded)
            {
                return PickedPoint { position: rounded, anchor: None, snap: Some(Snap::Grid) };
            }
        }
        PickedPoint::free(pointer)
    }

    /// @brief 원호 끝을 지나는 접선 근처에서만 포인터를 그 접선에 투영한다.
    pub(crate) fn tangent_point(
        &self, id: Uuid, end: Endpoint, projection: &Projection, position: Point<Pixels>,
    ) -> Option<Coordinate>
    {
        let arc = self.paths.get(&id)?.curve;
        let Curve::Arc { center, .. } = arc else
        {
            return None;
        };
        let base = arc.endpoints()[end.index()];
        let radius = distance(base, center);
        if radius <= 1e-9
        {
            return None;
        }
        let tangent = [(base[1] - center[1]) / radius, (center[0] - base[0]) / radius];
        let cursor = projection.model(position);
        let along = (cursor[0] - base[0]) * tangent[0] + (cursor[1] - base[1]) * tangent[1];
        let target = [base[0] + along * tangent[0], base[1] + along * tangent[1]];
        (along.abs() * projection.scale > HIT_DIP && pointer_distance(projection.apply(target), position) <= HIT_DIP)
            .then_some(target)
    }

    /// @brief 선택 도체의 실제 끝점과 미확정 위치를 화면의 서로 다른 표식으로 그린다.
    pub(crate) fn paint_endpoints(
        &self, window: &mut Window, projection: &Projection, id: Uuid, preview: Option<EndpointPreview>,
    )
    {
        let Some(path) = self.paths.get(&id) else
        {
            return;
        };
        let curve = preview.map_or(path.curve, |preview| preview.curve);
        if preview.is_some()
        {
            stroke(window, curve.vertices().into_iter().map(|vertex| projection.apply(vertex)), px(2.), rgb(0x087f72).into());
        }
        for (end, vertex) in Endpoint::BOTH.into_iter().zip(curve.endpoints())
        {
            let center = projection.apply(vertex);
            let rim = Bounds::new(center - point(px(5.), px(5.)), size(px(10.), px(10.)));
            window.paint_quad(fill(rim, rgb(0xffffff)));
            let outer = Bounds::new(center - point(px(4.), px(4.)), size(px(8.), px(8.)));
            window.paint_quad(fill(outer, rgb(0x136bc6)));
            if !path.permits(end)
            {
                let inner = Bounds::new(center - point(px(2.), px(2.)), size(px(4.), px(4.)));
                window.paint_quad(fill(inner, rgb(0xffffff)));
            }
        }
        if let Some(preview) = preview
        {
            preview.cursor.paint(window, projection);
        }
    }
}

impl Projection
{
    /// @brief 화면의 포인터 위치를 같은 투영으로 그린 기판의 밀리미터 좌표로 되돌린다.
    pub(crate) fn model(&self, point: Point<Pixels>) -> Coordinate
    {
        [self.center[0] + f64::from(point.x - self.anchor.x) / self.scale,
            self.center[1] + f64::from(self.anchor.y - point.y) / self.scale]
    }

    pub(crate) fn grid_step(&self) -> f64
    {
        let minimum = 18.0 / self.scale;
        let power = 10.0_f64.powf(minimum.log10().floor());
        [1.0, 2.0, 5.0, 10.0].into_iter().map(|multiple| multiple * power)
            .find(|step| *step >= minimum).unwrap_or(10.0 * power)
    }

    /// @brief 스냅 계산과 같은 간격의 격자를 클리핑 영역 안에 그린다.
    pub(crate) fn paint_grid(&self, window: &mut Window, bounds: Bounds<Pixels>)
    {
        let step = self.grid_step();
        let [left, bottom] = self.model(point(bounds.left(), bounds.bottom()));
        let [right, top] = self.model(point(bounds.right(), bounds.top()));
        let ticks = |minimum: f64, maximum: f64| {
            let start = (minimum / step).ceil();
            (0..=(maximum / step - start).floor() as i32).map(move |index| (start + f64::from(index)) * step)
        };
        let color = rgb(0xecf1f6).into();
        for tick in ticks(left, right)
        {
            let x = self.apply([tick, 0.]).x;
            stroke(window, [point(x, bounds.top()), point(x, bounds.bottom())].into_iter(), px(1.), color);
        }
        for tick in ticks(bottom, top)
        {
            let y = self.apply([0., tick]).y;
            stroke(window, [point(bounds.left(), y), point(bounds.right(), y)].into_iter(), px(1.), color);
        }
    }
}

fn distance(a: Coordinate, b: Coordinate) -> f64
{
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn pointer_distance(a: Point<Pixels>, b: Point<Pixels>) -> f64
{
    f64::from(a.x - b.x).hypot(f64::from(a.y - b.y))
}

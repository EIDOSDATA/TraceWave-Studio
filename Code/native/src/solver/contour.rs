//! @brief 저장 평면 도체의 실제 외곽, 포함·접촉과 고정 Yee 격자 표현을 검사한다.

use crate::{Error, Result};
use std::f64::consts::{PI, TAU};

mod perforated;
pub(super) use perforated::perforated_region;

pub(super) const TOLERANCE_MM: f64 = 1e-9;
pub(super) const MAX_VERTICES: usize = 512;
pub(super) const MAX_POLYGON_SET_VERTICES: usize = 8192;
type Point = [f64; 2];

pub(super) struct Contour
{
    pub vertices: Vec<Point>,
    bounds: [Point; 2],
}

impl Contour
{
    /// @brief 단일 비자기교차 외곽을 검증하고 접촉 검사에 쓸 경계를 계산한다.
    pub(super) fn new(vertices: Vec<Point>) -> Result<Self>
    {
        if vertices.len() > MAX_VERTICES
        {
            return Err(Error::Resource("도체 외곽은 최대 512개 꼭짓점을 지원합니다."));
        }
        if vertices.len() < 3 || vertices.iter().flatten().any(|value| !value.is_finite() || value.abs() > 1e6)
        {
            return Err(Error::Geometry("도체 외곽에 유한한 꼭짓점 세 개 이상이 필요합니다."));
        }
        let mut bounds = [vertices[0]; 2];
        for point in &vertices
        {
            for axis in 0..2
            {
                bounds[0][axis] = bounds[0][axis].min(point[axis]);
                bounds[1][axis] = bounds[1][axis].max(point[axis]);
            }
        }
        let edges = edges(&vertices).collect::<Vec<_>>();
        let twice_area = twice_area(&vertices);
        if twice_area.abs() <= TOLERANCE_MM.powi(2) || edges.iter().any(|&(a, b)| distance(a, b) <= TOLERANCE_MM)
        {
            return Err(Error::Geometry("도체 외곽에 넓이와 중복되지 않는 변이 필요합니다."));
        }
        for (index, &(a, b)) in edges.iter().enumerate()
        {
            let (_, c) = edges[(index + 1) % edges.len()];
            if on_edge(a, b, c) || on_edge(b, c, a)
            {
                return Err(Error::Geometry("도체 외곽에서 인접 변이 겹칩니다."));
            }
            for (other, &(c, d)) in edges.iter().enumerate().skip(index + 2)
            {
                if index == 0 && other + 1 == edges.len()
                {
                    continue;
                }
                if intersects(a, b, c, d)
                {
                    return Err(Error::Geometry("도체 외곽의 변이 서로 교차합니다."));
                }
            }
        }
        Ok(Self {vertices, bounds})
    }

    pub(super) fn inside_board(&self, size: Point) -> bool
    {
        self.bounds[0].iter().all(|coord| *coord >= -TOLERANCE_MM)
            && self.bounds[1].iter().zip(size).all(|(coord, limit)| *coord <= limit + TOLERANCE_MM)
    }

    /// @brief 꼭짓점이나 변 위를 포함한 실제 도체 영역을 확인한다.
    pub(super) fn contains(&self, point: Point) -> bool
    {
        if !within(self.bounds, point)
        {
            return false;
        }
        let mut inside = false;
        for (a, b) in edges(&self.vertices)
        {
            if on_edge(a, b, point)
            {
                return true;
            }
            if (a[1] > point[1]) != (b[1] > point[1])
                && point[0] < a[0] + (b[0] - a[0]) * (point[1] - a[1]) / (b[1] - a[1])
            {
                inside = !inside;
            }
        }
        inside
    }

    /// @brief 평면 외곽의 실제 접촉이나 포함을 검사한다.
    pub(super) fn touches(&self, other: &Self) -> bool
    {
        if self.bounds_separated(other, TOLERANCE_MM)
        {
            return false;
        }
        self.contains(other.vertices[0]) || other.contains(self.vertices[0])
            || edges(&self.vertices).any(|(a, b)| edges(&other.vertices).any(|(c, d)| intersects(a, b, c, d)))
    }

    /// @brief 서로 다른 시트의 윤곽이 허용 거리 이내에서 포함·교차·접근하는지 검사한다.
    pub(super) fn within_gap(&self, other: &Self, gap: f64) -> bool
    {
        if self.bounds_separated(other, gap)
        {
            return false;
        }
        self.touches(other) || edges(&self.vertices).any(|(a, b)| edges(&other.vertices).any(|(c, d)| {
            [(a, c, d), (b, c, d), (c, a, b), (d, a, b)].into_iter()
                .any(|(point, start, stop)| segment_distance_squared(point, start, stop) <= gap * gap)
        }))
    }

    fn bounds_separated(&self, other: &Self, gap: f64) -> bool
    {
        (0..2).any(|axis| self.bounds[1][axis] < other.bounds[0][axis] - gap
            || other.bounds[1][axis] < self.bounds[0][axis] - gap)
    }

    /// @brief 고정 Yee 격자에서 외곽을 벗어나지 않고 덮이는 전기장 변을 찾는다.
    pub(super) fn resolved_by(&self, mesh: &[Vec<f64>; 3]) -> bool
    {
        self.inside_mesh(mesh) && any_yee_edge(mesh, self.bounds, |point| self.contains(point))
    }

    /// @brief 도체 전체가 모델의 직교 격자 경계 안에 있는지 확인한다.
    pub(super) fn inside_mesh(&self, mesh: &[Vec<f64>; 3]) -> bool
    {
        (0..2).all(|axis| mesh[axis].first().is_some_and(|line| self.bounds[0][axis] >= line - TOLERANCE_MM)
            && mesh[axis].last().is_some_and(|line| self.bounds[1][axis] <= line + TOLERANCE_MM))
    }

    /// @brief 외곽 안의 X·Y 전기장 변을 격자 노드 쌍으로 순회한다.
    pub(super) fn visit_yee_edges(&self, mesh: &[Vec<f64>; 3], mut visit: impl FnMut([usize; 2], [usize; 2]))
    {
        for axis in 0..2
        {
            let parallel = &mesh[axis];
            let cross = &mesh[1 - axis];
            let first = parallel.partition_point(|line| *line < self.bounds[0][axis] - TOLERANCE_MM).saturating_sub(1);
            let end = parallel.partition_point(|line| *line <= self.bounds[1][axis] + TOLERANCE_MM).min(parallel.len() - 1);
            let lower = cross.partition_point(|line| *line < self.bounds[0][1 - axis] - TOLERANCE_MM);
            let upper = cross.partition_point(|line| *line <= self.bounds[1][1 - axis] + TOLERANCE_MM);
            for index in first..end
            {
                let midpoint = (parallel[index] + parallel[index + 1]) * 0.5;
                for (offset, &line) in cross[lower..upper].iter().enumerate()
                {
                    let mut point = [line; 2];
                    point[axis] = midpoint;
                    if self.contains(point)
                    {
                        let mut start = [lower + offset; 2];
                        start[axis] = index;
                        let mut stop = start;
                        stop[axis] += 1;
                        visit(start, stop);
                    }
                }
            }
        }
    }
}

fn any_yee_edge(mesh: &[Vec<f64>; 3], bounds: [Point; 2], mut matches: impl FnMut(Point) -> bool) -> bool
{
    (0..2).any(|axis| mesh[axis].windows(2).any(|edge| {
        let mid = (edge[0] + edge[1]) * 0.5;
        if mid < bounds[0][axis] - TOLERANCE_MM || mid > bounds[1][axis] + TOLERANCE_MM
        {
            return false;
        }
        mesh[1-axis].iter().any(|line| {
            let mut point = [*line; 2];
            point[axis] = mid;
            within(bounds, point) && matches(point)
        })
    }))
}

fn edges(points: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_
{
    points.iter().copied().zip(points.iter().copied().cycle().skip(1))
}

fn twice_area(points: &[Point]) -> f64
{
    edges(points).map(|(a, b)| cross(points[0], a, b)).sum()
}

fn distance(a: Point, b: Point) -> f64
{
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn segment_distance_squared(point: Point, start: Point, stop: Point) -> f64
{
    let [dx, dy] = [stop[0] - start[0], stop[1] - start[1]];
    let [px, py] = [point[0] - start[0], point[1] - start[1]];
    let fraction = ((px * dx + py * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
    (px - fraction * dx).powi(2) + (py - fraction * dy).powi(2)
}

fn cross(a: Point, b: Point, c: Point) -> f64
{
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn within(bounds: [Point; 2], point: Point) -> bool
{
    (0..2).all(|axis| point[axis] >= bounds[0][axis] - TOLERANCE_MM && point[axis] <= bounds[1][axis] + TOLERANCE_MM)
}

fn on_edge(a: Point, b: Point, point: Point) -> bool
{
    let bounds = [std::array::from_fn(|axis| a[axis].min(b[axis])), std::array::from_fn(|axis| a[axis].max(b[axis]))];
    within(bounds, point) && cross(a, b, point).abs() <= distance(a, b) * TOLERANCE_MM
}

fn intersects(a: Point, b: Point, c: Point, d: Point) -> bool
{
    on_edge(a, b, c) || on_edge(a, b, d) || on_edge(c, d, a) || on_edge(c, d, b)
        || ((cross(a, b, c) > 0.) != (cross(a, b, d) > 0.) && (cross(c, d, a) > 0.) != (cross(c, d, b) > 0.))
}

/// @brief 기판 평면에서 패드 폭과 길이에 보존된 회전을 적용한다.
pub(super) fn rectangle(center: Point, size: Point, angle: f64) -> Vec<Point>
{
    let [x, y] = size.map(|size| size * 0.5);
    let (sine, cosine) = angle.sin_cos();
    [[-x, -y], [x, -y], [x, y], [-x, y]].map(|[x, y]| {
        [center[0] + x * cosine - y * sine, center[1] + x * sine + y * cosine]
    }).to_vec()
}

/// @brief 실제 원형 끝의 처짐 오차가 설정값 이내인 도체 외곽을 순서대로 만든다.
pub(super) fn rounded(start: Point, end: Option<Point>, radius: f64, tolerance: f64) -> Result<Vec<Point>>
{
    if !radius.is_finite() || radius <= TOLERANCE_MM
    {
        return Err(Error::Geometry("원형 도체의 폭 또는 지름이 유효하지 않습니다."));
    }
    let sweep = if end.is_some() {PI} else {TAU};
    let mut steps = circle_steps(radius, sweep, tolerance)?;
    let mut points = Vec::new();
    if let Some(end) = end
    {
        if distance(start, end) <= TOLERANCE_MM
        {
            return Err(Error::Geometry("직선 도체의 시작과 끝에 양의 간격이 필요합니다."));
        }
        steps += steps % 2;
        if (steps + 1) * 2 > MAX_VERTICES
        {
            return Err(Error::Resource("두 원형 끝단의 합산 꼭짓점 수가 상한을 넘습니다."));
        }
        let direction = (end[1] - start[1]).atan2(end[0] - start[0]);
        for (center, phase) in [(end, direction - PI * 0.5), (start, direction + PI * 0.5)]
        {
            points.extend((0..=steps).map(|index| point_on_circle(center, radius, phase + sweep * index as f64 / steps as f64)));
        }
    }
    else
    {
        points.extend((0..steps).map(|index| point_on_circle(start, radius, sweep * index as f64 / steps as f64)));
    }
    Ok(points)
}

fn circle_steps(radius: f64, sweep: f64, tolerance: f64) -> Result<usize>
{
    let turn = (2. * (1. - tolerance / radius).clamp(-1., 1.).acos()).min(PI / 8.);
    let required = (sweep.abs() / turn).ceil();
    if !required.is_finite() || required > MAX_VERTICES as f64
    {
        return Err(Error::Resource("지정한 곡선 오차에서 필요한 도체 꼭짓점 수가 상한을 넘습니다."));
    }
    Ok((required as usize).max(1))
}

fn arc_points(center: Point, radius: f64, start: f64, sweep: f64, tolerance: f64) -> Result<Vec<Point>>
{
    let mut steps = circle_steps(radius, sweep, tolerance)?;
    if (sweep.abs() - PI).abs() <= 1e-12
    {
        steps += steps % 2;
    }
    Ok((0..=steps).map(|index| point_on_circle(center, radius, start + sweep * index as f64 / steps as f64)).collect())
}

/// @brief 열린 원호 중심선과 둥근 두 끝단으로 단일 도체 외곽 및 해석적 경계를 만든다.
pub(super) fn open_arc(center: Point, radius: f64, width: f64, start: f64, sweep: f64, tolerance: f64)
    -> Result<(Vec<Point>, [Point; 2])>
{
    let half = width * 0.5;
    let inner = radius - half;
    if width <= 2. * TOLERANCE_MM || inner < tolerance || start.to_degrees().abs() > 1e6
        || !sweep.is_finite() || !(1e-12..TAU).contains(&sweep.abs())
    {
        return Err(Error::Geometry("열린 원호의 반지름, 폭 또는 방향 범위를 확인하십시오."));
    }
    let end = start + sweep;
    let a = point_on_circle(center, radius, start);
    let b = point_on_circle(center, radius, end);
    if sweep.abs() > PI && distance(a, b) <= width + 2. * tolerance
    {
        return Err(Error::Geometry("원호의 두 둥근 끝단이 교차하거나 근사 오차보다 가깝습니다."));
    }
    let sign = sweep.signum();
    let mut vertices = arc_points(center, radius + half, start, sweep, tolerance)?;
    vertices.extend(arc_points(b, half, end, sign * PI, tolerance)?.into_iter().skip(1));
    vertices.extend(arc_points(center, inner, end, -sweep, tolerance)?.into_iter().skip(1));
    let mut closing = arc_points(a, half, start + sign * PI, sign * PI, tolerance)?;
    closing.pop();
    vertices.extend(closing.into_iter().skip(1));
    Ok((vertices, arc_bounds(center, radius, start, sweep)))
}

/// @brief 원호 양끝과 포함된 사분면 극각을 사용해 중심선의 실제 경계를 구한다.
pub(super) fn arc_bounds(center: Point, radius: f64, start: f64, sweep: f64) -> [Point; 2]
{
    let sign = sweep.signum();
    let mut bounds = [point_on_circle(center, radius, start); 2];
    for point in std::iter::once(point_on_circle(center, radius, start + sweep)).chain((0..4).map(|index| index as f64 * PI * 0.5)
        .filter(|angle| ((angle - start) * sign).rem_euclid(TAU) <= sweep.abs() + 1e-12)
        .map(|angle| point_on_circle(center, radius, angle)))
    {
        for axis in 0..2
        {
            bounds[0][axis] = bounds[0][axis].min(point[axis]);
            bounds[1][axis] = bounds[1][axis].max(point[axis]);
        }
    }
    bounds
}

/// @brief 닫힌 원호의 구멍을 남기는 네 구간 다각형을 조각별로 만든다.
pub(super) fn closed_ring(center: Point, radius: f64, width: f64, start: f64, sweep: f64, tolerance: f64,
    mesh: &[Vec<f64>; 3]) -> Result<Vec<Contour>>
{
    let half = width * 0.5;
    let inner = radius - half;
    if width <= 2. * TOLERANCE_MM || inner < tolerance || start.to_degrees().abs() > 1e6
        || (sweep.abs() - TAU).abs() > 1e-12
    {
        return Err(Error::Geometry("닫힌 원호의 반지름, 폭과 한 바퀴의 각도를 확인하십시오."));
    }
    let margin = inner - tolerance;
    let bounds = [center.map(|coord| coord - margin), center.map(|coord| coord + margin)];
    if !any_yee_edge(mesh, bounds, |point| distance(point, center) < margin)
    {
        return Err(Error::Geometry("닫힌 원호의 안쪽 빈 공간을 고정 격자로 해상할 수 없습니다."));
    }
    let quarter = sweep.signum() * PI * 0.5;
    (0..4).map(|index| {
        let start = start + index as f64 * quarter;
        let mut polygon = arc_points(center, radius + half, start, quarter, tolerance)?;
        polygon.extend(arc_points(center, inner, start + quarter, -quarter, tolerance)?);
        Contour::new(polygon)
    }).collect()
}

fn point_on_circle(center: Point, radius: f64, angle: f64) -> Point
{
    let (sine, cosine) = angle.sin_cos();
    [center[0] + radius * cosine, center[1] + radius * sine]
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn concave_footprints_do_not_touch_across_their_empty_area()
    {
        let outline = Contour::new(vec![[0.,0.],[4.,0.],[4.,1.],[1.,1.],[1.,4.],[0.,4.]]).unwrap();
        let separate = Contour::new(rectangle([2.,2.], [1.,1.], 0.)).unwrap();
        let touching = Contour::new(rectangle([1.5,2.], [1.,1.], 0.)).unwrap();
        assert!(outline.contains([1.,1.]));
        assert!(!outline.contains([2.,2.]));
        assert!(!outline.touches(&separate));
        assert!(outline.touches(&touching));
        assert!(Contour::new(vec![[0.,0.],[3.,1.],[0.,2.],[1.,0.]]).is_err());
    }

    #[test]
    fn rounded_conductor_keeps_its_endcaps_and_rejects_an_unresolved_footprint()
    {
        let outline = Contour::new(rounded([2.,3.], Some([7.,3.]), 1., 0.025).unwrap()).unwrap();
        assert!(outline.contains([1.,3.]));
        assert!(outline.contains([8.,3.]));
        assert!(!outline.contains([8.,4.]));
        let mesh = [vec![0.,1.,2.,3.,4.,5.,6.,7.,8.,9.], vec![0.,1.,2.,3.,4.,5.], vec![0.,1.,2.]];
        assert!(outline.resolved_by(&mesh));
        let within_cell = Contour::new(rounded([2.2,2.2], None, 0.01, 0.001).unwrap()).unwrap();
        assert!(!within_cell.resolved_by(&mesh));
    }

    #[test]
    fn open_arc_preserves_both_directions_and_checks_cap_intersection()
    {
        let center = [15., 4.5 - 10. * 3_f64.sqrt()];
        let (clockwise, bounds) = open_arc(center, 20., 2., 120_f64.to_radians(), -60_f64.to_radians(), 0.025).unwrap();
        let (opposite, other_bounds) = open_arc(center, 20., 2., 60_f64.to_radians(), 60_f64.to_radians(), 0.025).unwrap();
        assert!(bounds.iter().flatten().zip(other_bounds.iter().flatten()).all(|(a, b)| (a-b).abs() < 1e-9));
        assert_eq!(clockwise.len(), 38);
        assert!(Contour::new(clockwise).unwrap().contains([5.,4.5]));
        assert!(Contour::new(opposite).unwrap().contains([25.,4.5]));
        assert!(matches!(open_arc(center, 20., 2., 0., TAU-0.01, 0.025), Err(Error::Geometry(_))));
    }

    #[test]
    fn closed_ring_resolves_a_void_without_filling_it_with_pec()
    {
        let mesh = [vec![0.,1.,2.,3.,4.,5.,6.], vec![0.,1.,2.,3.,4.,5.,6.], vec![0.,1.,2.]];
        let ring = closed_ring([3.,3.], 2., 0.4, 0., -TAU, 0.025, &mesh).unwrap();
        assert_eq!(ring.len(), 4);
        assert!(ring.iter().any(|part| part.contains([5.,3.])));
        assert!(ring.iter().all(|part| !part.contains([3.,3.])));
        assert!(matches!(closed_ring([2.2,2.2], 0.03, 0.02, 0., TAU, 0.001, &mesh), Err(Error::Geometry(_))));
    }
}

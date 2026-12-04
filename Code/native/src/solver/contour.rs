//! @brief 저장 평면 도체의 실제 외곽, 포함·접촉과 고정 Yee 격자 표현을 검사한다.

use crate::{Error, Result};
use std::f64::consts::{PI, TAU};

pub(super) const TOLERANCE_MM: f64 = 1e-9;
pub(super) const MAX_VERTICES: usize = 512;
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
        let twice_area = edges.iter().map(|&(a, b)| cross(vertices[0], a, b)).sum::<f64>();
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
        if (0..2).any(|axis| self.bounds[1][axis] < other.bounds[0][axis] - TOLERANCE_MM
            || other.bounds[1][axis] < self.bounds[0][axis] - TOLERANCE_MM)
        {
            return false;
        }
        self.contains(other.vertices[0]) || other.contains(self.vertices[0])
            || edges(&self.vertices).any(|(a, b)| edges(&other.vertices).any(|(c, d)| intersects(a, b, c, d)))
    }

    /// @brief 고정 Yee 격자에서 외곽을 벗어나지 않고 덮이는 전기장 변을 찾는다.
    pub(super) fn resolved_by(&self, mesh: &[Vec<f64>; 3]) -> bool
    {
        if (0..2).any(|axis| mesh[axis].first().is_none_or(|line| self.bounds[0][axis] < line - TOLERANCE_MM)
            || mesh[axis].last().is_none_or(|line| self.bounds[1][axis] > line + TOLERANCE_MM))
        {
            return false;
        }
        (0..2).any(|axis| mesh[axis].windows(2).any(|edge| {
            let mid = (edge[0] + edge[1]) * 0.5;
            if mid < self.bounds[0][axis] - TOLERANCE_MM || mid > self.bounds[1][axis] + TOLERANCE_MM
            {
                return false;
            }
            mesh[1-axis].iter().any(|line| {
                let mut point = [*line; 2];
                point[axis] = mid;
                self.contains(point)
            })
        }))
    }
}

fn edges(points: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_
{
    points.iter().copied().zip(points.iter().copied().cycle().skip(1))
}

fn distance(a: Point, b: Point) -> f64
{
    (b[0] - a[0]).hypot(b[1] - a[1])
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
    let turn = (2. * (1. - tolerance / radius).clamp(-1., 1.).acos()).min(PI / 8.);
    let sweep = if end.is_some() {PI} else {TAU};
    let required = (sweep / turn).ceil();
    if !required.is_finite() || required > MAX_VERTICES as f64
    {
        return Err(Error::Resource("지정한 곡선 오차에서 필요한 도체 꼭짓점 수가 상한을 넘습니다."));
    }
    let mut steps = required as usize;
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
}

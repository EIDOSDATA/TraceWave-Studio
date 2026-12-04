//! @brief 유향 삼각형을 Yee 보간 매듭에서 나누어 곡면 전력 스펙트럼을 적분한다.

use super::{Bounds, Component, Sum, real_product, sort_knots};
use crate::{Error, Result, canonical_hash};
use serde_json::{Value, json};
use std::collections::HashSet;

type Point = [f64; 3];
type Triangle = [Point; 3];

const MAX_FACES: usize = 4_096;
const MAX_FRAGMENTS: usize = 32_768;
const GAUSS: [(f64, f64); 4] = [
    (0.06943184420297371, 0.1739274225687269),
    (0.33000947820757187, 0.3260725774312731),
    (0.6699905217924281, 0.3260725774312731),
    (0.9305681557970262, 0.1739274225687269),
];

pub(super) fn integrate(surface: &Value, common: &Bounds, components: &[Component<'_>; 6], vertices: &[Point],
    triangles: &[[usize; 3]]) -> Result<Value>
{
    let (geometry, area, closed) = validate_mesh(vertices, triangles, common)?;
    let pieces = fragments(&geometry, components)?;
    let mut total = Sum::default();
    for &[origin,b,c] in &pieces
    {
        let ab = subtract(b,origin);
        let ac = subtract(c,origin);
        let normal = cross(ab,ac);
        for (u,wu) in GAUSS
        {
            for (v,wv) in GAUSS
            {
                let point = std::array::from_fn(|axis| origin[axis] + u * ab[axis] + (1. - u) * v * ac[axis]);
                let [ex,ey,ez,hx,hy,hz] = components.each_ref().map(|component| component.interpolate(point));
                let density = [real_product(ey,hz) - real_product(ez,hy),
                    real_product(ez,hx) - real_product(ex,hz),real_product(ex,hy) - real_product(ey,hx)];
                let dot = density.iter().zip(normal).map(|(component,weight)| component * weight).sum::<f64>();
                total.add(dot * wu * wv * (1. - u) * 0.5e-6);
            }
        }
    }
    if !total.value().is_finite()
    {
        return Err(Error::Resource("곡면 통과량이 유한 복소장의 수치 범위를 넘었습니다."));
    }
    Ok(json!({"surface":{"kind":"mesh","sha256":canonical_hash(surface)?,"triangles":geometry.len(),"indexed_edges_closed":closed,
        "area_m2":area,"quadrature_points":16 * pieces.len()},"common_bounds_mm":common,"faces":[],
        "total_flux_w_s2":total.value(),"unit":"W*s^2","quadrature":"piecewise_triangle_duffy_gauss_4x4"}))
}

/// @brief 삼각형 인덱스, 공통 범위, 면적과 유향 모서리를 검사한다.
fn validate_mesh(vertices: &[Point], triangles: &[[usize; 3]], common: &Bounds) -> Result<(Vec<Triangle>, f64, bool)>
{
    if !(3..=MAX_FACES).contains(&vertices.len()) || !(1..=MAX_FACES).contains(&triangles.len())
    {
        return Err(Error::Resource("정점 3~4096개와 삼각형 1~4096개를 지정하십시오."));
    }
    if vertices.iter().any(|vertex| vertex.iter().zip(common).any(|(x,[lo,hi])| !(*lo..=*hi).contains(x)))
    {
        return Err(Error::Schema("정점에 여섯 성분의 공통 범위 안에 있는 XYZ mm 좌표를 입력하십시오."));
    }
    let mut edges = HashSet::with_capacity(3 * triangles.len());
    let mut seen = HashSet::with_capacity(triangles.len());
    let mut geometry = Vec::with_capacity(triangles.len());
    let mut area = Sum::default();
    for &[a,b,c] in triangles
    {
        let mut key = [a,b,c];
        key.sort_unstable();
        if key[2] >= vertices.len() || key[0] == key[1] || key[1] == key[2]
        {
            return Err(Error::Schema("서로 다른 유효 정점 인덱스 세 개로 삼각형을 지정하십시오."));
        }
        if !seen.insert(key)
        {
            return Err(Error::Schema("같은 삼각형을 두 번 적분할 수 없습니다."));
        }
        if ![(a,b),(b,c),(c,a)].into_iter().all(|edge| edges.insert(edge))
        {
            return Err(Error::Geometry("둘 이상의 삼각형이 같은 모서리 방향을 사용합니다."));
        }
        let triangle = [vertices[a],vertices[b],vertices[c]];
        let normal = cross(subtract(triangle[1],triangle[0]),subtract(triangle[2],triangle[0]));
        let twice_area = normal[0].hypot(normal[1]).hypot(normal[2]);
        if twice_area == 0. || !twice_area.is_finite()
        {
            return Err(Error::Geometry("면적이 0 또는 유한 범위 밖인 삼각형이 있습니다."));
        }
        area.add(twice_area * 0.5e-6);
        geometry.push(triangle);
    }
    let closed = edges.iter().all(|&(a,b)| edges.contains(&(b,a)));
    Ok((geometry, area.value(), closed))
}

fn fragments(triangles: &[Triangle], components: &[Component<'_>; 6]) -> Result<Vec<Triangle>>
{
    let knots: [Vec<f64>; 3] = std::array::from_fn(|axis| {
        let mut knots: Vec<_> = components.iter().flat_map(|component| component.axes[axis].iter().copied()).collect();
        sort_knots(&mut knots);
        knots
    });
    let mut pieces = Vec::new();
    for triangle in triangles
    {
        let mut polygons = vec![triangle.to_vec()];
        for (axis,axis_knots) in knots.iter().enumerate()
        {
            let [low,high] = extent(triangle, axis);
            for &knot in axis_knots.iter().filter(|knot| low < **knot && **knot < high)
            {
                let mut divided = Vec::with_capacity(polygons.len());
                for polygon in polygons
                {
                    let [lo,hi] = extent(&polygon, axis);
                    if lo < knot && knot < hi
                    {
                        divided.push(clip(&polygon, axis, knot, -1.));
                        divided.push(clip(&polygon, axis, knot, 1.));
                    }
                    else
                    {
                        divided.push(polygon);
                    }
                    if divided.len() + pieces.len() > MAX_FRAGMENTS
                    {
                        return Err(Error::Resource("곡면과 격자의 교차 조각이 32768개를 넘습니다."));
                    }
                }
                polygons = divided;
            }
        }
        for polygon in polygons
        {
            for pair in polygon[1..].windows(2)
            {
                if pieces.len() == MAX_FRAGMENTS
                {
                    return Err(Error::Resource("곡면의 적분 삼각 조각이 32768개를 넘습니다."));
                }
                pieces.push([polygon[0],pair[0],pair[1]]);
            }
        }
    }
    Ok(pieces)
}

/// @brief 매듭 평면의 한쪽을 남기고 교점의 수직 좌표를 실제 격자선과 일치시킨다.
fn clip(polygon: &[Point], axis: usize, knot: f64, side: f64) -> Vec<Point>
{
    let mut result = Vec::with_capacity(polygon.len() + 1);
    let mut previous = polygon[polygon.len() - 1];
    for &point in polygon
    {
        let before = previous[axis] - knot;
        let after = point[axis] - knot;
        if before < 0. && after > 0. || before > 0. && after < 0.
        {
            let fraction = before / (before - after);
            let mut hit = std::array::from_fn(|axis| previous[axis] + (point[axis] - previous[axis]) * fraction);
            hit[axis] = knot;
            result.push(hit);
        }
        if after * side >= 0.
        {
            result.push(point);
        }
        previous = point;
    }
    result
}

fn extent(points: &[Point], axis: usize) -> [f64; 2]
{
    points.iter().fold([f64::INFINITY,f64::NEG_INFINITY], |[lo,hi],point| [lo.min(point[axis]),hi.max(point[axis])])
}

fn subtract(a: Point, b: Point) -> Point
{
    std::array::from_fn(|axis| a[axis] - b[axis])
}

fn cross(a: Point, b: Point) -> Point
{
    [a[1] * b[2] - a[2] * b[1],a[2] * b[0] - a[0] * b[2],a[0] * b[1] - a[1] * b[0]]
}

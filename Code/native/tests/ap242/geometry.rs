//! @brief 네 변 표본에서 경계의 진행 방향과 기하 면의 법선이 일치하는지 대조한다.

use super::entities::{Data, forward, read, refs, vertex, xyz};
use super::topology::Edge;

type Vector = [f64; 3];

/// @brief 두 점의 차를 구한다.
fn subtract(a: Vector, b: Vector) -> Vector
{
    std::array::from_fn(|i| a[i] - b[i])
}

/// @brief 회전 방향을 보존하는 외적을 구한다.
fn cross([x, y, z]: Vector, [a, b, c]: Vector) -> Vector
{
    [y * c - z * b, z * a - x * c, x * b - y * a]
}

/// @brief 두 벡터의 내적을 구한다.
fn dot(a: Vector, b: Vector) -> f64
{
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// @brief 평면 및 원통면의 기준점과 축을 읽는다.
fn axis(data: &Data, shape: &str) -> (Vector, Vector)
{
    let placement = refs(read(data, refs(shape)[0], "AXIS2_PLACEMENT_3D"));
    let direction = xyz(data, placement[1]);
    assert!((dot(direction, direction) - 1.0).abs() < 1e-10);
    (xyz(data, placement[0]), direction)
}

/// @brief 대상 표본의 평면 경계는 꼭짓점을 현으로 이은 다각형으로도 진행 방향을 구분할 수 있다.
fn planar(data: &Data, origin: Vector, normal: Vector, edges: &[Edge]) -> f64
{
    let mut area = 0.0;
    for edge in edges
    {
        let start = subtract(vertex(data, edge.start), origin);
        let end = subtract(vertex(data, edge.end), origin);
        assert!(dot(start, normal).abs() < 1e-9);
        area += dot(cross(start, end), normal);
    }
    area
}

/// @brief 원통면에 쓰인 직선과 원호에서 실제 순회 방향의 접선을 얻는다.
fn tangent(data: &Data, edge: &Edge, point: Vector) -> Vector
{
    let curve = read(data, edge.curve, "EDGE_CURVE");
    let surface = read(data, refs(curve)[2], "SURFACE_CURVE");
    let geometry = &data[&refs(surface)[0]];
    if geometry.starts_with("LINE(")
    {
        return subtract(vertex(data, edge.end), vertex(data, edge.start));
    }
    assert!(geometry.starts_with("CIRCLE("));
    let (center, normal) = axis(data, geometry);
    let radial = subtract(point, center);
    let direction = cross(normal, radial);
    if forward(curve) == edge.forward
    {
        return direction;
    }
    direction.map(|v| -v)
}

/// @brief 원통면의 각 꼭짓점에서 진입·진출 접선의 외적과 반지름 방향을 대조한다.
fn cylindrical(data: &Data, shape: &str, edges: &[Edge], sign: f64)
{
    let (origin, normal) = axis(data, shape);
    let radius: f64 = shape.rsplit_once(',').unwrap().1.strip_suffix(')').unwrap().parse().unwrap();
    assert!(radius > 0.0);
    for (incoming, outgoing) in edges.iter().zip(edges.iter().cycle().skip(1))
    {
        let point = vertex(data, outgoing.start);
        let delta = subtract(point, origin);
        let radial = subtract(delta, normal.map(|v| v * dot(delta, normal)));
        assert!((dot(radial, radial) - radius * radius).abs() < 1e-9);
        let turn = cross(tangent(data, incoming, point), tangent(data, outgoing, point));
        assert!(dot(turn, radial) * sign > 0.0, "원통면 방향 불일치 #{}", outgoing.start);
    }
}

/// @brief 면의 same_sense는 기하 법선 비교에만 반영한다.
pub(super) fn verify(data: &Data, surface: usize, edges: &[Edge], same: bool)
{
    let shape = &data[&surface];
    let sign = if same
    {
        1.0
    }
    else
    {
        -1.0
    };
    if shape.starts_with("PLANE(")
    {
        let (origin, normal) = axis(data, shape);
        assert!(planar(data, origin, normal, edges) * sign > 0.0, "평면 방향 불일치 #{surface}");
    }
    else
    {
        assert!(shape.starts_with("CYLINDRICAL_SURFACE("));
        cylindrical(data, shape, edges, sign);
    }
}

//! @brief 구리면의 공통 평면 형상과 실제 도체 간격을 계산한다.

use crate::project::{canvas_scene, design_validation, drawing::{edges::{self, Edge}, pcb_board}};
use crate::{Error, Result};
use geo::{Area, BooleanOps, BoundingRect, Coord, Distance, Euclidean, LineString, MultiPolygon, Polygon, Relate, Simplify, Validation};
use geo::algorithm::bool_ops::unary_union;
use geo::algorithm::buffer::{Buffer, BufferStyle, LineJoin};
use serde_json::{Value, json};

const CHORD_MM: f64 = 1e-5;
const POINT_LIMIT: usize = 65_536;
const PART_LIMIT: usize = 16;
const FIELD: &str = "selection_ids";

/// @brief 기존 공차와 외곽을 사용하고 차집합을 결과 도체 및 실제 장애물과 다시 대조한다.
pub(super) fn fill(document: &Value, original: &Value, values: &Value, obstacles: Vec<Polygon>) -> Result<Vec<Polygon>>
{
    let gap = values["clearance_mm"].as_f64().filter(|value| *value > 0.0 && *value <= 1e6);
    let tolerance = gap.zip(values["tolerance_mm"].as_f64()).filter(|(gap, value)| *value > 0.0 && *value <= gap / 4.0);
    let Some((gap, tolerance)) = tolerance else
    {
        return Err(Error::Geometry("양수인 간격과 간격의 1/4 이하인 곡선 근사 허용값을 입력하세요.").at_field("tolerance_mm"));
    };
    let body = original_outline(document, original)?;
    let nearby: Vec<_> = obstacles.iter().filter(|obstacle| Euclidean.distance(&body, *obstacle) <= gap + 4.0 * tolerance).collect();
    if nearby.is_empty()
    {
        return Ok(vec![body]);
    }
    let blocked = unary_union(nearby);
    let step = std::f64::consts::PI / 16.0;
    let offset = (gap + CHORD_MM + 2.0 * tolerance) / (step / 2.0).cos();
    let excluded = blocked.buffer_with_style(BufferStyle::new(offset).line_join(LineJoin::Round(step)));
    let cut = body.difference(&excluded);
    if cut.0.is_empty()
    {
        return Err(Error::Geometry("채울 동박 면적이 남지 않았습니다.").at_field(FIELD));
    }
    // @brief 차집합의 교차점에 남는 반올림 오차는 0.1 nm까지만 허용한다.
    let boundary_guard = body.buffer(CHORD_MM / 100.0);
    let safe = |output: &MultiPolygon| output.is_valid()
        && (body.relate(output).is_covers() || boundary_guard.relate(output).is_covers())
        && Euclidean.distance(output, &blocked) >= gap + CHORD_MM;
    let simplified = cut.simplify(tolerance);
    let topology = |rows: &MultiPolygon| (rows.0.len(), rows.0.iter().map(|part| part.interiors().len()).sum::<usize>());
    let result = if topology(&simplified) == topology(&cut) && safe(&simplified) { simplified } else { cut };
    if !safe(&result)
    {
        return Err(Error::Geometry("실제 도체와의 요구 간격을 확인할 수 없습니다.").at_field("clearance_mm"));
    }
    if result.0.len() > PART_LIMIT
    {
        return Err(Error::Resource("한 구리면은 서로 떨어진 섬을 16개까지 지원합니다.").at_field(FIELD));
    }
    let mut parts = result.0;
    parts.sort_by(|first, second| {
        let first = first.bounding_rect().expect("동박 다각형 경계");
        let second = second.bounding_rect().expect("동박 다각형 경계");
        first.min().x.total_cmp(&second.min().x).then(first.min().y.total_cmp(&second.min().y))
            .then(first.max().x.total_cmp(&second.max().x)).then(first.max().y.total_cmp(&second.max().y))
    });
    Ok(parts)
}

/// @brief 원래 구리면의 경계가 편집 후에도 기판 안에 있는지 확인한다.
pub(super) fn original_outline(document: &Value, original: &Value) -> Result<Polygon>
{
    let body = conductor(document, original)?;
    let displayed = canvas_scene::displayed_board(document, &mut Vec::new());
    let within_board = if displayed["kind"] == "circle"
    {
        let center = edges::point(&displayed["center"])?;
        let radius = edges::positive(&displayed["radius"])?;
        body.exterior().0.iter().all(|p| (p.x - center[0]).hypot(p.y - center[1]) <= radius + 1e-9)
    }
    else
    {
        let (_, boundary) = edges::outline(&displayed)?;
        polygon(&[boundary])?.relate(&body).is_covers()
    };
    if !within_board
    {
        return Err(Error::Geometry("구리면 원래 외곽을 기판 안에 지정하세요.").at_field(FIELD));
    }
    Ok(body)
}

pub(super) fn conductor(document: &Value, row: &Value) -> Result<Polygon>
{
    let shape = canvas_scene::projected_shape(document, row)?;
    if row["kind"] == "via"
    {
        let center = edges::point(&shape["center"])?;
        let radius = edges::positive(&shape["finished_hole_diameter"])? / 2.0 + edges::positive(&shape["plating_thickness"])?;
        return polygon(&[vec![Edge::Arc {center, radius, start: 0.0, sweep: 360.0}]]);
    }
    polygon(&edges::shape(&shape)?)
}

pub(super) fn mechanical(document: &Value, row: &Value) -> Result<Polygon>
{
    let shape = pcb_board::profile_shape(document, &row["shape"])?;
    polygon(&pcb_board::boundary(&shape, 0.0)?)
}

/// @brief 도면의 유한 선과 원호를 저장하지 않는 계산용 다각형으로 변환한다.
fn polygon(boundaries: &[Vec<Edge>]) -> Result<Polygon>
{
    let mut total = 0;
    let mut rings = Vec::new();
    for edges in boundaries
    {
        let mut coordinates = Vec::new();
        for edge in edges
        {
            match *edge
            {
                Edge::Line {start: [x, y], ..} =>
                {
                    coordinates.push(Coord {x, y});
                }
                Edge::Arc {center, radius, start, sweep} =>
                {
                    let step = 2.0 * (1.0 - CHORD_MM / radius).clamp(-1.0, 1.0).acos();
                    let count = (sweep.abs().to_radians() / step).ceil().max(if sweep.abs() == 360.0 { 3.0 } else { 1.0 });
                    if !count.is_finite() || count > (POINT_LIMIT - total - coordinates.len()) as f64
                    {
                        return Err(Error::Resource("구리면 계산의 곡선 꼭짓점 상한을 초과했습니다.").at_field(FIELD));
                    }
                    for index in 0..count as usize
                    {
                        let [x, y] = edges::polar(center, radius, start + sweep * index as f64 / count);
                        coordinates.push(Coord {x, y});
                    }
                }
            }
            if total + coordinates.len() > POINT_LIMIT
            {
                return Err(Error::Resource("구리면 계산의 꼭짓점 상한을 초과했습니다.").at_field(FIELD));
            }
        }
        total += coordinates.len();
        rings.push(LineString::new(coordinates));
    }
    let mut rings = rings.into_iter();
    let exterior = rings.next().ok_or(Error::Geometry("계산할 평면 원래 외곽이 없습니다.").at_field(FIELD))?;
    let shape = Polygon::new(exterior, rings.collect());
    if !shape.is_valid() || shape.unsigned_area() <= 0.0
    {
        return Err(Error::Geometry("구리면 계산용 평면 외곽의 교차와 면적을 확인하십시오.").at_field(FIELD));
    }
    Ok(shape)
}

pub(super) fn point(document: &Value, raw: &Value) -> Result<geo::Point>
{
    let get = |index: usize| design_validation::scalar(document, &raw[index], "length")?
        .map(|value| value / 0.001).ok_or(Error::Geometry("구리면에 연결한 위치 수량이 미정입니다."));
    Ok(geo::Point::new(get(0)?, get(1)?))
}

/// @brief 구리면 기존 꼭짓점은 SI, 표시 단위와 출처를 그대로 보존한다.
pub(super) fn region_row(document: &Value, original: &Value, polygon: &Polygon) -> Result<Value>
{
    let mut source = Vec::new();
    let mut refs = Vec::new();
    for xy in original["outer"].as_array().into_iter().flatten().chain(
        original["holes"].as_array().into_iter().flatten().flat_map(|loop_value| loop_value.as_array().into_iter().flatten()))
    {
        let position = point(document, xy)?;
        source.push((position, xy));
        for raw in xy.as_array().into_iter().flatten()
        {
            if raw.get("parameter_id").is_some()
            {
                return Err(Error::Conflict("원래 외곽 좌표에 연결된 매개변수를 먼저 확인하세요.").at_field(FIELD));
            }
            for source_ref in raw["source_refs"].as_array().into_iter().flatten()
            {
                if !refs.contains(&source_ref)
                {
                    refs.push(source_ref);
                }
            }
        }
    }
    if conductor(document, original)? == *polygon
    {
        return Ok(original.clone());
    }
    let convert = |coordinate: &Coord| source.iter().find(|(point, _)| point.x() == coordinate.x && point.y() == coordinate.y)
        .map_or_else(|| json!([coordinate.x, coordinate.y].map(|number|
            json!({"value_si":number * 0.001, "dimension":"length", "display_unit":"mm", "status":"user_entered", "source_refs":refs}))),
            |(_,raw)| (*raw).clone());
    let outer = canonical_ring(polygon.exterior(), false);
    let mut holes = polygon.interiors().iter().map(|ring| canonical_ring(ring, true)).collect::<Vec<_>>();
    holes.sort_by(|left, right| ordered(&left[0], &right[0]));
    let mut row = original.clone();
    row["outer"] = json!(outer.iter().map(convert).collect::<Vec<_>>());
    row["holes"] = json!(holes.iter().map(|hole| hole.iter().map(convert).collect::<Vec<_>>()).collect::<Vec<_>>());
    Ok(row)
}

fn ordered(left: &Coord, right: &Coord) -> std::cmp::Ordering
{
    left.x.total_cmp(&right.x).then(left.y.total_cmp(&right.y))
}

fn canonical_ring(ring: &LineString, clockwise: bool) -> Vec<Coord>
{
    let mut points = ring.0[..ring.0.len() - 1].to_vec();
    if (Polygon::new(ring.clone(), Vec::new()).signed_area() < 0.0) != clockwise
    {
        points.reverse();
    }
    for point in &mut points
    {
        point.x += 0.0;
        point.y += 0.0;
    }
    if let Some((start, _)) = points.iter().enumerate().min_by(|(_, left), (_, right)| ordered(left, right))
    {
        points.rotate_left(start);
    }
    points
}

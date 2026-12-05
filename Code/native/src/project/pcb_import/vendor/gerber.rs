//! @brief 제조사 Gerber의 원래 노광 순서, 개구와 경계를 실제 동박으로 결합한다.

use super::super::manufacturing::Point;
use super::super::manufacturing::regions::{bounds,ring};
use super::geometry::polygon;
use super::{Error,Result};
use crate::project::drawing::pcb_board::cam::input::read_gerber_data;
use geo::algorithm::orient::{Direction,Orient};
use geo::{Area,Polygon,Relate,Validation};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay::{IntOverlayOptions,Overlay};
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::overlay::{FloatOverlay,OverlayOptions};
use i_overlay::i_float::int::point::IntPoint;
use i_overlay::i_shape::int::shape::IntShapes;
use serde_json::Value;
use std::collections::BTreeMap;
use std::f64::consts::{PI,TAU};

pub(super) const CHORD_MM: f64 = 0.002;
pub(super) const OVERLAY_GRID_MM: f64 = 1e-7;
pub(super) const MACRO_MARKER: &str = ".TraceWaveVendorMacro";
const GRID_SCALE: f64 = 10_000_000.0;
const REGION_CHORD_MM: f64 = 1e-5;
const MAX_REGION_POINTS: usize = 65_536;
const MAX_ANGLE_SEGMENTS: usize = 4096;
const BAD_COPPER: Error = Error::Geometry("Gerber 합성이 유효한 닫힌 동박을 만들지 못했습니다.");
const BAD_OBJECT: Error = Error::Schema("공급사 Gerber 기하의 명시 치수 또는 좌표를 확인할 수 없습니다.");

pub(super) type Macros<'a> = BTreeMap<&'a str,Vec<Polygon<f64>>>;

/// @brief 승인 원문의 실제 Gerber 객체에 밝은 도체와 지우는 영역을 원문 순서로 적용한다.
pub(super) fn effective(normalized: &str, macros: &Macros<'_>) -> Result<Vec<Polygon<f64>>>
{
    let report = read_gerber_data(normalized.as_bytes(),super::super::MAX_BYTES as usize)?;
    let objects = report["objects"].as_array().ok_or(BAD_OBJECT)?;
    let mut current = Vec::new();
    let mut positive = Vec::new();
    for item in objects
    {
        let shapes = artwork(item,macros)?;
        let clips = grid_shapes(&shapes);
        let dark = item["polarity"] == "dark";
        let rule = if dark {OverlayRule::Union} else {OverlayRule::Difference};
        current = overlay_grid(&current,&clips,rule);
        if dark
        {
            positive.push(shapes);
        }
    }
    let mut areas = from_grid(current)?;
    if areas.is_empty()
    {
        return Err(BAD_COPPER);
    }
    let mut indexed = Vec::new();
    for area in areas.drain(..)
    {
        let earliest = positive.iter().position(|features| features.iter().any(|feature| {
            feature.relate(&area).matches("2********").unwrap_or_default()
        })).ok_or(BAD_COPPER)?;
        indexed.push((earliest,area));
    }
    indexed.sort_by(|(a,first),(b,second)| a.cmp(b).then_with(|| {
        let first = bounds(first);
        let second = bounds(second);
        first.iter().zip(second).map(|(left,right)| left.total_cmp(&right))
            .find(|order| !order.is_eq()).unwrap_or(std::cmp::Ordering::Equal)
    }));
    Ok(indexed.into_iter().map(|(_,area)| area).collect())
}

/// @brief 양자화하지 않은 개구 도형을 하나의 정확한 원본 flash 경계로 결합한다.
pub(super) fn unite(shapes: &[Polygon<f64>]) -> Result<Vec<Polygon<f64>>>
{
    let subject: Vec<_> = shapes.iter().flat_map(|shape| oriented_rings(shape)).collect();
    let mut overlay = FloatOverlay::<Point,i64>::from_subj_custom(&subject,OverlayOptions::ogc(),Default::default());
    overlay.overlay(OverlayRule::Subject,FillRule::Positive).into_iter().map(valid_polygon).collect()
}

fn artwork(item: &Value, macros: &Macros<'_>) -> Result<Vec<Polygon<f64>>>
{
    match item["kind"].as_str()
    {
        Some("region") => regions(&item["loops"]),
        Some("flash") => flash(item,macros),
        Some("stroke") => Ok(vec![stroke(item)?]),
        _ => Err(Error::Unsupported("공급사 Gerber의 지원하지 않는 동박 항목입니다.")),
    }
}

fn flash(item: &Value, macros: &Macros<'_>) -> Result<Vec<Polygon<f64>>>
{
    let aperture = &item["aperture"];
    let center = coordinate(&item["center_mm"])?;
    if let Some(key) = aperture["attributes"][MACRO_MARKER][0].as_str()
    {
        let macro_shapes = macros.get(key).ok_or(BAD_OBJECT)?;
        return macro_shapes.iter().map(|shape| {
            let loops = std::iter::once(shape.exterior()).chain(shape.interiors()).map(|line| {
                ring(line).into_iter().map(|[x,y]| [x+center[0],y+center[1]]).collect()
            }).collect();
            valid_polygon(loops)
        }).collect();
    }
    let size = &aperture["size_mm"];
    match aperture["kind"].as_str()
    {
        Some("C") => Ok(vec![circle(center,scalar(&size[0])?/2.0)?]),
        Some("R") =>
        {
            let [x,y] = center;
            let [w,h] = coordinate(size)?;
            Ok(vec![valid_polygon(vec![vec![[x-w/2.0,y-h/2.0],[x+w/2.0,y-h/2.0],
                [x+w/2.0,y+h/2.0],[x-w/2.0,y+h/2.0]]])?])
        }
        _ => Err(Error::Unsupported("제조사 패턴의 지원하지 않는 flash aperture입니다.")),
    }
}

fn stroke(item: &Value) -> Result<Polygon<f64>>
{
    let edge = &item["edge"];
    if edge["kind"] != "line"
    {
        return Err(Error::Unsupported("제조사 패턴의 지원하지 않는 Gerber stroke입니다."));
    }
    let first = coordinate(&edge["start"])?;
    let last = coordinate(&edge["end"])?;
    let radius = scalar(&item["width_mm"])?/2.0;
    let angle = (last[1]-first[1]).atan2(last[0]-first[0]);
    let steps = quarter_segments(radius)?*2;
    let mut points = Vec::with_capacity(steps*2+2);
    for (center,base) in [(last,angle-PI/2.0),(first,angle+PI/2.0)]
    {
        for index in 0..=steps
        {
            points.push(radial(center,radius,base+PI*index as f64/steps as f64));
        }
    }
    valid_polygon(vec![points])
}

pub(super) fn circle(center: Point, radius: f64) -> Result<Polygon<f64>>
{
    let steps = quarter_segments(radius)?*4;
    let points = (0..steps).map(|index| radial(center,radius,-TAU*index as f64/steps as f64)).collect();
    valid_polygon(vec![points])
}

fn quarter_segments(radius: f64) -> Result<usize>
{
    if radius <= 0.0
    {
        return Err(Error::Geometry("공급사 원형 aperture의 지름이 양수가 아닙니다."));
    }
    let count = (PI/(4.0*(1.0-CHORD_MM/radius).max(-1.0).acos())).ceil().max(2.0);
    if !count.is_finite() || count > MAX_ANGLE_SEGMENTS as f64
    {
        return Err(Error::Resource("제조사 원형 aperture의 경계 수 상한을 넘습니다."));
    }
    Ok(count as usize)
}

fn radial(center: Point, radius: f64, angle: f64) -> Point
{
    [center[0]+radius*angle.cos(),center[1]+radius*angle.sin()]
}

/// @brief 원문 region의 폐곡선을 홀짝 규칙으로 결합하고 선언한 현 오차로 원호를 읽는다.
fn regions(loops: &Value) -> Result<Vec<Polygon<f64>>>
{
    let loops = loops.as_array().ok_or(BAD_OBJECT)?;
    let mut contours = Vec::new();
    let mut total = 0;
    for loop_data in loops
    {
        let edges = loop_data.as_array().ok_or(BAD_OBJECT)?;
        let mut points = Vec::new();
        for edge in edges
        {
            if edge["kind"] == "line"
            {
                if total+points.len() >= MAX_REGION_POINTS
                {
                    return Err(Error::Resource("제조사 Gerber 영역의 꼭짓점 상한을 초과했습니다."));
                }
                points.push(coordinate(&edge["start"])?);
            }
            else
            {
                append_arc(edge,MAX_REGION_POINTS-total,&mut points)?;
            }
        }
        total += points.len();
        let shape = valid_polygon(vec![points])?;
        contours.push(ring(shape.exterior()));
    }
    let mut overlay = FloatOverlay::<Point,i64>::from_subj_custom(&contours,OverlayOptions::ogc(),Default::default());
    overlay.overlay(OverlayRule::Subject,FillRule::EvenOdd).into_iter().map(valid_polygon).collect()
}

fn append_arc(edge: &Value, limit: usize, points: &mut Vec<Point>) -> Result<()>
{
    if edge["kind"] != "arc"
    {
        return Err(BAD_OBJECT);
    }
    let radius = scalar(&edge["radius"])?;
    let start = scalar(&edge["start_deg"])?.to_radians();
    let sweep = scalar(&edge["sweep_deg"])?.to_radians();
    let center = coordinate(&edge["center"])?;
    if radius <= 0.0
    {
        return Err(BAD_OBJECT);
    }
    let increment = 2.0*(1.0-REGION_CHORD_MM/radius).max(-1.0).acos();
    let count = (sweep.abs()/increment).ceil().max(1.0);
    if !count.is_finite() || count as usize > limit.saturating_sub(points.len())
    {
        return Err(Error::Resource("검수 polygon의 유한 꼭짓점 상한을 초과했습니다."));
    }
    for index in 0..count as usize
    {
        points.push(radial(center,radius,start+sweep*index as f64/count));
    }
    Ok(())
}

fn grid_shapes(shapes: &[Polygon<f64>]) -> IntShapes<i64>
{
    shapes.iter().map(|shape| {
        oriented_rings(shape).into_iter().map(|loop_data| loop_data.into_iter().map(|[x,y]| {
            let quantize = |value: f64| (value*GRID_SCALE+0.5).floor() as i64;
            IntPoint::new(quantize(x),quantize(y))
        }).collect()).collect()
    }).collect()
}

fn overlay_grid(subject: &IntShapes<i64>, clip: &IntShapes<i64>, rule: OverlayRule) -> IntShapes<i64>
{
    let options = IntOverlayOptions {ogc:true,..IntOverlayOptions::default()};
    let mut overlay = Overlay::<i64>::from_subj_and_clip_custom(subject,clip,options,Default::default());
    overlay.overlay(rule,FillRule::Positive)
}

/// @brief 원래 두 도체의 교차를 같은 격자로 계산하고 각각의 소스 동박은 보존한다.
pub(super) fn intersection(first: &[Polygon<f64>], second: &[Polygon<f64>]) -> Result<Vec<Polygon<f64>>>
{
    from_grid(overlay_grid(&grid_shapes(first),&grid_shapes(second),OverlayRule::Intersect))
}

fn from_grid(shapes: IntShapes<i64>) -> Result<Vec<Polygon<f64>>>
{
    shapes.into_iter().map(|loops| {
        let loops = loops.into_iter().map(|points| points.into_iter().map(|point| {
            [point.x as f64/GRID_SCALE,point.y as f64/GRID_SCALE]
        }).collect()).collect();
        valid_polygon(loops).map(|shape| shape.orient(Direction::Reversed))
    }).collect()
}

fn oriented_rings(shape: &Polygon<f64>) -> Vec<Vec<Point>>
{
    let oriented = shape.orient(Direction::Default);
    std::iter::once(oriented.exterior()).chain(oriented.interiors()).map(ring).collect()
}

pub(super) fn valid_polygon(loops: Vec<Vec<Point>>) -> Result<Polygon<f64>>
{
    polygon(loops).filter(|shape| shape.is_valid() && shape.unsigned_area() > 0.0).ok_or(BAD_COPPER)
}

fn coordinate(value: &Value) -> Result<Point>
{
    Ok([scalar(&value[0])?,scalar(&value[1])?])
}

fn scalar(value: &Value) -> Result<f64>
{
    value.as_f64().filter(|value| value.is_finite() && value.abs() <= 1e6).ok_or(BAD_OBJECT)
}

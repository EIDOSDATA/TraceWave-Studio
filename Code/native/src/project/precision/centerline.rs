//! @brief 선과 원호의 유한 구간을 실제 중심선에서 자르거나 연장한다.

use super::*;
use crate::project::drawing::{curve_boolean::{TOLERANCE_MM,intersections,parameter,piece,position,span},edges::{Edge,Point}};

pub(super) fn centerline(document: &Value, row: &Value) -> Result<Edge>
{
    match row["kind"].as_str()
    {
        Some("line_path") => Ok(Edge::Line {start:transform::point(document,&row["start"])?,end:transform::point(document,&row["end"])?}),
        Some("arc_path") => Ok(Edge::Arc {center:transform::point(document,&row["center"])?,
            radius:transform::value(document,&row["radius"],"mm","geometry.radius")?,
            start:transform::value(document,&row["start_angle"],"deg","geometry.start_angle")?,
            sweep:transform::value(document,&row["sweep_angle"],"deg","geometry.sweep_angle")?}),
        _ => Err(Error::Unsupported("열린 선 또는 원호를 선택하십시오.").at_field("selection_ids")),
    }
}

pub(super) fn distance(a: Point, b: Point) -> f64
{
    (a[0]-b[0]).hypot(a[1]-b[1])
}

pub(super) fn open_span(edge: Edge) -> Result<f64>
{
    let length = span(edge);
    if !length.is_finite() || length <= TOLERANCE_MM
    {
        return Err(Error::Geometry("유한한 길이를 가진 중심선을 선택하십시오.").at_field("selection_ids"));
    }
    Ok(length)
}

pub(super) fn closed(edge: Edge) -> bool
{
    matches!(edge,Edge::Arc {sweep,..} if sweep.abs() >= 360.0-1e-9)
}

pub(super) fn update_point(document: &Value, row: &mut Value, next: Point, field: &'static str) -> Result<()>
{
    for (axis,number) in next.into_iter().enumerate()
    {
        transform::update(document,&mut row[axis],number,"mm",field)?;
    }
    Ok(())
}

/// @brief 원호의 중심과 반지름, 기존 형상의 단위와 출처를 유지한다.
pub(super) fn resize(document: &Value, source: &Value, edge: Edge, low: f64, high: f64) -> Result<Value>
{
    let mut output = source.clone();
    match piece(edge,low,high)
    {
        Edge::Line {start,end} =>
        {
            if low != 0.0
            {
                update_point(document,&mut output["start"],start,"geometry.start")?;
            }
            if high != 1.0
            {
                update_point(document,&mut output["end"],end,"geometry.end")?;
            }
        }
        Edge::Arc {start,sweep,..} =>
        {
            if low != 0.0
            {
                transform::update(document,&mut output["start_angle"],start,"deg","geometry.start_angle")?;
            }
            transform::update(document,&mut output["sweep_angle"],sweep,"deg","geometry.sweep_angle")?;
        }
    }
    Ok(output)
}

fn side(values: &Value, name: &'static str) -> Result<usize>
{
    match values[name].as_str()
    {
        Some("start") => Ok(0),
        Some("end") => Ok(1),
        _ => Err(Error::Schema("시작점 또는 끝점을 지정하십시오.").at_field(name)),
    }
}

pub(super) fn split(document: &Value, row: &Value, values: &Value, origin: Uuid) -> Result<Vec<Value>>
{
    let edge = centerline(document,row)?;
    if closed(edge)
    {
        return Err(Error::Unsupported("열린 원호를 선택하십시오.").at_field("selection_ids"));
    }
    let fraction = transform::number(&values["percent"],"percent")?/100.0;
    let epsilon = TOLERANCE_MM/open_span(edge)?;
    if fraction <= epsilon || fraction >= 1.0-epsilon
    {
        return Err(Error::Geometry("분할 위치는 중심선의 두 끝 사이여야 합니다.").at_field("percent"));
    }
    let first = resize(document,row,edge,0.0,fraction)?;
    let mut end = resize(document,row,edge,fraction,1.0)?;
    identify(document,&mut end,origin,"split-end")?;
    Ok(vec![first,end])
}

pub(super) fn identify(document: &Value, row: &mut Value, origin: Uuid, label: &str) -> Result<()>
{
    let labels = super::super::canvas_scene::labels(rows(&document["geometry"]))?;
    let prefix = super::super::canvas_scene::shape_name_prefix(row);
    let name = super::super::canvas_scene::numbered_name(prefix,labels.values().map(String::as_str));
    row["id"] = json!(Uuid::new_v5(&origin,label.as_bytes()));
    row["name"] = json!(name);
    Ok(())
}

pub(super) fn extend(document: &Value, row: &Value, values: &Value) -> Result<Vec<Value>>
{
    let side = side(values,"endpoint")?;
    let distance = transform::number(&values["distance_mm"],"distance_mm")?;
    if distance <= TOLERANCE_MM || distance > transform::MAX_MM
    {
        return Err(Error::Geometry("연장 길이는 0.00000001 mm보다 크고 1000000 mm 이하여야 합니다.").at_field("distance_mm"));
    }
    let edge = centerline(document,row)?;
    let fraction = distance/open_span(edge)?;
    if matches!(edge,Edge::Arc {sweep,..} if sweep.abs()*(1.0+fraction) >= 360.0-1e-9)
    {
        return Err(Error::Geometry("연장한 원호의 각도는 한 바퀴 미만이어야 합니다.").at_field("distance_mm"));
    }
    let (low,high) = if side == 0 {(-fraction,1.0)} else {(0.0,1.0+fraction)};
    Ok(vec![resize(document,row,edge,low,high)?])
}

pub(super) fn edit_to_boundary(document: &Value, selected: &[Value], values: &Value, operation: &str) -> Result<Vec<Value>>
{
    let target = identity(&values["target_id"])?;
    let target = selected.iter().position(|row| row["id"] == json!(target))
        .ok_or_else(|| Error::Schema("선택한 도체 중 편집 대상을 지정하십시오.").at_field("target_id"))?;
    super::super::design_edit::validate_removed_geometry(document,selected[target]["id"].as_str().unwrap_or_default())?;
    let edge = centerline(document,&selected[target])?;
    let boundary = centerline(document,&selected[1-target])?;
    let range = if operation == "curve_trim"
    {
        let side = side(values,"keep")?;
        trim(edge,boundary,side)?
    }
    else
    {
        let side = side(values,"endpoint")?;
        extend_to_boundary(edge,boundary,side)?
    };
    let mut output = selected.to_vec();
    output[target] = resize(document,&selected[target],edge,range[0],range[1])?;
    Ok(output)
}

fn trim(edge: Edge, boundary: Edge, keep: usize) -> Result<[f64;2]>
{
    if closed(edge)
    {
        return Err(Error::Unsupported("닫힌 원호는 열린 원호로 바꾼 뒤 자르십시오.").at_field("target_id"));
    }
    let epsilon = TOLERANCE_MM/open_span(edge)?;
    let positions = intersections(edge,boundary)?.into_iter().map(|item| item[0]).filter(|t| *t > epsilon && *t < 1.0-epsilon);
    let cut = if keep == 0 {positions.max_by(f64::total_cmp)} else {positions.min_by(f64::total_cmp)}
        .ok_or_else(|| Error::Geometry("대상 내부에서 경계와 만나는 교차점을 찾을 수 없습니다.").at_field("target_id"))?;
    Ok(if keep == 0 {[0.0,cut]} else {[cut,1.0]})
}

fn extend_to_boundary(edge: Edge, boundary: Edge, side: usize) -> Result<[f64;2]>
{
    let length = open_span(edge)?;
    let base = side as f64;
    let direction = if side == 0 {-1.0} else {1.0};
    let fraction = match (edge,boundary)
    {
        (Edge::Arc {sweep,..},_) => 360.0/sweep.abs()-1.0,
        (_,Edge::Line {start,end}) =>
        {
            let extent = position(edge,base);
            (distance(extent,start).max(distance(extent,end))+1.0)/length
        }
        (_,Edge::Arc {center,radius,..}) => (distance(position(edge,base),center)+radius+1.0)/length,
    };
    if fraction*length <= TOLERANCE_MM
    {
        return Err(Error::Geometry("한 바퀴 미만의 열린 원호를 선택하십시오.").at_field("target_id"));
    }
    let extension = piece(edge,base,base+direction*fraction);
    let crossings = match intersections(extension,boundary)
    {
        Ok(points) => points,
        Err(Error::Unsupported(_)) =>
        {
            let start = position(extension,0.0);
            let on = |curve,point| -> Result<Option<f64>> {
                Ok(parameter(curve,point)?.filter(|t| distance(position(curve,*t),point) <= TOLERANCE_MM))
            };
            if on(boundary,start)?.is_some()
            {
                return Err(Error::Conflict("선택한 끝이 이미 같은 경계에 닿아 있습니다.").at_field("endpoint"));
            }
            [0.0,1.0].into_iter().map(|t| Ok(on(extension,position(boundary,t))?.map(|hit| [hit,t])))
                .collect::<Result<Vec<_>>>()?.into_iter().flatten().collect()
        }
        Err(error) => return Err(error),
    };
    let t = crossings.into_iter().map(|pair| pair[0]).filter(|t| t*fraction*length > TOLERANCE_MM).min_by(f64::total_cmp)
        .ok_or_else(|| Error::Geometry("선택한 끝의 진행 방향에서 경계를 만날 수 없습니다.").at_field("endpoint"))?;
    let end = base+direction*t*fraction;
    if matches!(edge,Edge::Arc {sweep,..} if sweep.abs()*(1.0+(end-base).abs()) >= 360.0-1e-9)
    {
        return Err(Error::Geometry("교점까지 연장하면 원호가 닫힙니다.").at_field("endpoint"));
    }
    Ok(if side == 0 {[end,1.0]} else {[0.0,end]})
}

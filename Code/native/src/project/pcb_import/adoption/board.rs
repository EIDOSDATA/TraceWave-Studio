//! @brief PCB 원문의 외곽을 현재 보드와 비교하고 분리된 내부 절삭을 만든다.

use super::model::{Section,Store,length,point,read_point,reference};
use super::*;
use crate::project::canvas_scene::{point as model_point,quantity as model_quantity};
use crate::project::pcb_import::manufacturing::{Point,distance};
use crate::project::pcb_import::manufacturing::regions::polygon;
use geo::{Area,Contains,Intersects,Polygon,Relate,Validation};

const BAD_OUTLINE: Error = Error::Unsupported("원·직선 폐곡선 이외의 기판 경계를 적용할 수 없습니다.");
const POSITION_TOLERANCE_MM: f64 = 1e-6;
const CONTACT_TOLERANCE_MM: f64 = 1e-8;

enum Shape
{
    Circle {center: Point,radius: f64},
    Polygon(Polygon<f64>),
}

/// @brief 현재 외곽은 유지하고 원문에서 완전히 분리된 절삭만 반영한다.
pub(super) fn apply(store: &mut Store<'_>, path: &str, edges: &Value) -> Result<()>
{
    let edges = edges.as_array().filter(|edges| edges.len() <= 1088)
        .ok_or(Error::Resource("기판 경계가 유한 수입 상한을 초과했습니다."))?;
    let mut shapes = source_shapes(edges)?;
    if !(1..=17).contains(&shapes.len())
    {
        return Err(Error::Resource("기존 외곽 하나와 내부 절삭 최대 16개만 수입합니다."));
    }
    let board = &store.document["board"];
    let board_id = identity(&board["id"])?;
    let expected = Shape::board(store.document,&board["outline"])?;
    let mut matching = shapes.iter().enumerate().filter(|(_,shape)| shape.same_outline(&expected)).map(|(index,_)| index);
    let outer = matching.next().filter(|_| matching.next().is_none())
        .ok_or(Error::Conflict("원본 Edge.Cuts와 현재 기판 외곽이 다릅니다. 기판을 묵시 교체하지 않습니다."))?;
    shapes.remove(outer);
    let mut existing: Vec<_> = board["cutouts"].as_array().into_iter().flatten().map(|cutout| {
        Shape::saved_cutout(store.document,&cutout["shape"])
    }).collect::<Result<_>>()?;
    for (index,shape) in shapes.into_iter().enumerate()
    {
        if !expected.strictly_contains(&shape)
        {
            return Err(Error::Unsupported("내부 절삭은 기존 기판 안에 완전히 분리되어 있어야 합니다."));
        }
        if existing.iter().any(|other| shape.overlaps(other))
        {
            return Err(Error::Conflict("기존·새 절삭의 중복, 접점, 교차 또는 중첩은 묵시 병합하지 않습니다."));
        }
        let origin = format!("{path}:edge-cutout:{index}");
        let reference = reference(store.upload,&origin);
        let row = json!({"shape":shape.as_record(&reference),"frame_id":store.frame,"surface_cut_ids":[]});
        store.append(Section::Cutout,&origin,"",row)?;
        existing.push(shape);
    }
    store.bind(&format!("{path}:profile"),"board",board_id);
    Ok(())
}

fn source_shapes(edges: &[Value]) -> Result<Vec<Shape>>
{
    let mut shapes = Vec::new();
    let mut lines = Vec::new();
    for edge in edges
    {
        match edge["kind"].as_str()
        {
            Some("circle") => shapes.push(circle(read_point(&edge["center_mm"])?,model::number(&edge["radius_mm"])?)?),
            Some("rect") => shapes.push(Shape::Polygon(validate_polygon(read_vertices(&edge["outer_mm"])?)?)),
            Some("line") => lines.push((read_point(&edge["start_mm"])?,read_point(&edge["end_mm"])?)),
            _ => return Err(BAD_OUTLINE),
        }
    }
    while !lines.is_empty()
    {
        let (start,mut end) = lines.remove(0);
        let mut points = vec![start];
        while end != start
        {
            if points.len() >= 64 || points.contains(&end)
            {
                return Err(BAD_OUTLINE);
            }
            points.push(end);
            let mut choices = lines.iter().enumerate().filter_map(|(index,&(first,last))| {
                if first == end {Some((index,last))} else if last == end {Some((index,first))} else {None}
            });
            let (index,next) = choices.next().filter(|_| choices.next().is_none()).ok_or(BAD_OUTLINE)?;
            lines.remove(index);
            end = next;
        }
        shapes.push(Shape::Polygon(validate_polygon(points)?));
    }
    Ok(shapes)
}

impl Shape
{
    fn board(document: &Value, outline: &Value) -> Result<Self>
    {
        let length = |key| model_quantity(document,&outline[key],"length","mm");
        match outline["kind"].as_str().unwrap_or("rectangle")
        {
            "rectangle" =>
            {
                let (w,h) = (length("width")?,length("height")?);
                if w <= 0.0 || h <= 0.0
                {
                    return Err(BAD_OUTLINE);
                }
                Ok(Self::Polygon(validate_polygon(vec![[0.0,0.0],[w,0.0],[w,h],[0.0,h]])?))
            }
            "circle" => circle(model_point(document,&outline["center"])?,length("radius")?),
            "polygon" => Ok(Self::Polygon(validate_polygon(saved_vertices(document,&outline["outer"])?)?)),
            _ => Err(BAD_OUTLINE),
        }
    }

    fn saved_cutout(document: &Value, outline: &Value) -> Result<Self>
    {
        match outline["kind"].as_str()
        {
            Some("circle") => circle(model_point(document,&outline["center"])?,
                model_quantity(document,&outline["diameter"],"length","mm")?/2.0),
            Some("polygon") if outline["holes"].as_array().is_some_and(Vec::is_empty) =>
                Ok(Self::Polygon(validate_polygon(saved_vertices(document,&outline["outer"])?)?)),
            _ => Err(BAD_OUTLINE),
        }
    }

    fn same_outline(&self, other: &Self) -> bool
    {
        match (self,other)
        {
            (Self::Circle {center:a,radius:r},Self::Circle {center:b,radius:s}) =>
                distance(*a,*b) <= POSITION_TOLERANCE_MM && (r-s).abs() <= POSITION_TOLERANCE_MM,
            (Self::Polygon(a),Self::Polygon(b)) =>
            {
                let (a,b) = (vertices(a),vertices(b));
                a.len() == b.len() && (0..b.len()).any(|offset| {
                    [false,true].into_iter().any(|reversed| a.iter().enumerate().all(|(i,&point)| {
                        let index = if reversed {offset+b.len()-i} else {offset+i};
                        distance(point,b[index%b.len()]) <= POSITION_TOLERANCE_MM
                    }))
                })
            }
            _ => false,
        }
    }

    fn strictly_contains(&self, inner: &Self) -> bool
    {
        match (self,inner)
        {
            (Self::Circle {center:a,radius:r},Self::Circle {center:b,radius:s}) =>
                distance(*a,*b)+s+CONTACT_TOLERANCE_MM < *r,
            (Self::Circle {center,radius},Self::Polygon(inner)) =>
                vertices(inner).iter().all(|&point| distance(point,*center)+CONTACT_TOLERANCE_MM < *radius),
            (Self::Polygon(outer),Self::Circle {center,radius}) =>
                outer.contains(&geo::Point::new(center[0],center[1])) && edge_distance(outer,*center) > radius+CONTACT_TOLERANCE_MM,
            (Self::Polygon(outer),Self::Polygon(inner)) =>
                outer.relate(inner).matches("T**FF*FF*").unwrap_or_default(),
        }
    }

    fn overlaps(&self, other: &Self) -> bool
    {
        match (self,other)
        {
            (Self::Circle {center:a,radius:r},Self::Circle {center:b,radius:s}) =>
                distance(*a,*b) <= r+s+CONTACT_TOLERANCE_MM,
            (Self::Polygon(shape),Self::Circle {center,radius}) | (Self::Circle {center,radius},Self::Polygon(shape)) =>
                shape.contains(&geo::Point::new(center[0],center[1])) || edge_distance(shape,*center) <= radius+CONTACT_TOLERANCE_MM,
            (Self::Polygon(first),Self::Polygon(second)) => first.intersects(second),
        }
    }

    fn as_record(&self, reference: &str) -> Value
    {
        match self
        {
            Self::Circle {center,radius} => json!({"kind":"circle","center":point(*center,reference),
                "diameter":length(2.0*radius,reference)}),
            Self::Polygon(shape) =>
            {
                let outer: Vec<_> = vertices(shape).into_iter().map(|value| point(value,reference)).collect();
                json!({"kind":"polygon","outer":outer,"holes":[]})
            }
        }
    }
}

fn read_vertices(value: &Value) -> Result<Vec<Point>>
{
    value.as_array().ok_or(BAD_OUTLINE)?.iter().map(read_point).collect()
}

fn saved_vertices(document: &Value, value: &Value) -> Result<Vec<Point>>
{
    value.as_array().ok_or(BAD_OUTLINE)?.iter().map(|point| model_point(document,point)).collect()
}

fn vertices(shape: &Polygon<f64>) -> Vec<Point>
{
    let points = &shape.exterior().0;
    points[..points.len()-1].iter().map(|point| [point.x,point.y]).collect()
}

fn validate_polygon(points: Vec<Point>) -> Result<Polygon<f64>>
{
    if !(3..=64).contains(&points.len()) || points.first() == points.last()
    {
        return Err(BAD_OUTLINE);
    }
    polygon(vec![points]).filter(|shape| shape.is_valid() && shape.unsigned_area() > 0.0).ok_or(BAD_OUTLINE)
}

fn circle(center: Point, radius: f64) -> Result<Shape>
{
    if !radius.is_finite() || radius <= 0.0
    {
        return Err(Error::Geometry("기판 원 경계의 지름이 유효하지 않습니다."));
    }
    Ok(Shape::Circle {center,radius})
}

fn edge_distance(shape: &Polygon<f64>, [x,y]: Point) -> f64
{
    shape.exterior().0.windows(2).map(|edge| {
        let [first,last] = [edge[0],edge[1]];
        let (dx,dy) = (last.x-first.x,last.y-first.y);
        let ratio = (((x-first.x)*dx+(y-first.y)*dy)/(dx*dx+dy*dy)).clamp(0.0,1.0);
        (x-first.x-dx*ratio).hypot(y-first.y-dy*ratio)
    }).fold(f64::INFINITY,f64::min)
}

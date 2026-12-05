//! @brief 검토한 제조사 동박의 영역과 결정적인 원문 분할 순서를 구성한다.

use super::super::manufacturing::Point;
use super::super::manufacturing::regions::{bounds,ring};
pub(super) use super::super::manufacturing::regions::polygon;
use super::{Error,Result,loss};
use geo::algorithm::kernels::{Kernel,Orientation,RobustKernel};
use geo::algorithm::orient::{Direction,Orient};
use geo::{Area,Coord,LineString,Polygon,Relate,Validation};
use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::overlay::{FloatOverlay,OverlayOptions};
use serde_json::{Value,json};

const MAX_POINTS: usize = 64;
const MAX_HOLES: usize = 8;
const MAX_SPLIT_DEPTH: usize = 8;
const MAX_REGIONS: usize = 128;
const SEGMENT_TOLERANCE_MM: f64 = 1e-9;
const BAD_SPLIT: Error = Error::Geometry("공급사 동박 분할에서 원래 면적과 경계를 확인할 수 없습니다.");

pub(super) struct Copper<'a>
{
    pub layer: &'a str,
    pub side: &'a str,
    pub label: &'a str,
    pub path: &'a str,
    pub shape: Polygon<f64>,
}

/// @brief 다른 도체에 완전히 포함된 조각의 원본은 남기고 편집용 도형의 중복만 제거한다.
pub(super) fn regions(input: Vec<Copper<'_>>, losses: &mut Vec<Value>) -> Result<Vec<Value>>
{
    let mut rows = Vec::new();
    let mut redundant = 0;
    let mut splits = 0;
    let sizes: Vec<_> = input.iter().map(|item| item.shape.unsigned_area()).collect();
    for (index,item) in input.iter().enumerate()
    {
        if input.iter().enumerate().any(|(candidate,other)| other.path == item.path && other.layer == item.layer
            && sizes[candidate] > sizes[index] && other.shape.relate(&item.shape).is_covers())
        {
            redundant += 1;
            continue;
        }
        let mut pieces = Vec::new();
        let simplified = simplify(&item.shape)?;
        split(simplified,0,&mut pieces)?;
        splits += pieces.len().saturating_sub(1);
        for (part,shape) in pieces.into_iter().enumerate()
        {
            if rows.len() == MAX_REGIONS
            {
                return Err(Error::Resource("제조사 안테나 편집 영역 수가 128개를 초과했습니다."));
            }
            let source = format!("{}:{}:{}:{}",item.path,item.layer,index+1,part+1);
            let outer = ring(shape.exterior());
            let holes: Vec<_> = shape.interiors().iter().map(ring).collect();
            rows.push(json!({"source_id":source,"layer":item.layer,"side":item.side,"label":item.label,
                "outer_mm":outer,"holes_mm":holes}));
        }
    }
    if redundant > 0
    {
        let mut omitted = loss("vendor_redundant_copper","같은 층의 넓은 동박에 전부 포함된 폐곡선은 별도 도형을 중복 생성하지 않습니다.");
        omitted["contours_preserved_in_original"] = json!(redundant);
        losses.push(omitted);
    }
    if splits > 0
    {
        losses.push(loss("vendor_bounds_split","정점이 많은 동박을 면적을 유지하는 여러 편집 영역으로 나눕니다."));
    }
    Ok(rows)
}

/// @brief 방향과 출발점을 보존하며 정확히 같은 선분 위의 불필요한 정점만 제거한다.
fn simplify(shape: &Polygon<f64>) -> Result<Polygon<f64>>
{
    let rings = std::iter::once(shape.exterior()).chain(shape.interiors()).map(|line| {
        let mut points: Vec<_> = line.0[..line.0.len()-1].to_vec();
        let mut index = 0;
        while index < points.len() && points.len() > 3
        {
            let last = points[(index+points.len()-1)%points.len()];
            let point = points[index];
            let next = points[(index+1)%points.len()];
            let inside = (point.x-last.x)*(point.x-next.x)+(point.y-last.y)*(point.y-next.y) <= 0.0;
            if inside && RobustKernel::orient2d(last,point,next) == Orientation::Collinear
            {
                points.remove(index);
                index = index.saturating_sub(1);
            }
            else
            {
                index += 1;
            }
        }
        points.into_iter().map(|point| [point.x,point.y]).collect()
    }).collect();
    polygon(rings).filter(Validation::is_valid).ok_or(BAD_SPLIT)
}

/// @brief 편집 정점 상한을 넘는 영역을 긴 축의 중앙에서 나누고 실제 분할 면적을 검증한다.
fn split(shape: Polygon<f64>, depth: usize, output: &mut Vec<Polygon<f64>>) -> Result<()>
{
    let total = std::iter::once(shape.exterior()).chain(shape.interiors())
        .map(|line| line.0.len()-1).sum::<usize>();
    if total <= MAX_POINTS && shape.interiors().len() <= MAX_HOLES
    {
        output.push(shape);
        return Ok(());
    }
    if depth >= MAX_SPLIT_DEPTH
    {
        return Err(Error::Resource("공급사 동박이 편집 영역 분할 상한을 초과했습니다."));
    }
    let [x,y,right,top] = bounds(&shape);
    let clips = if right-x >= top-y
    {
        let middle = (x+right)/2.0;
        [rectangle(x,y,middle,top),rectangle(middle,y,right,top)]
    }
    else
    {
        let middle = (y+top)/2.0;
        [rectangle(x,y,right,middle),rectangle(x,middle,right,top)]
    };
    let oriented = shape.orient(Direction::Default);
    let subject: Vec<_> = std::iter::once(oriented.exterior()).chain(oriented.interiors()).map(ring).collect();
    let source_area = shape.unsigned_area();
    let mut children = Vec::new();
    for clip in clips
    {
        let mut overlay = FloatOverlay::<Point,i64>::from_subj_and_clip_custom(&subject,&clip,OverlayOptions::ogc(),Default::default());
        let mut result = Vec::new();
        for loops in overlay.overlay(OverlayRule::Intersect,FillRule::Positive)
        {
            let child = polygon(loops).filter(Validation::is_valid).ok_or(BAD_SPLIT)?.orient(Direction::Reversed);
            let (order,child) = align_child(&shape,child);
            result.push((order,child));
        }
        result.sort_by(|(a,_),(b,_)| a.cmp(b));
        children.extend(result.into_iter().map(|(_,child)| child));
    }
    let child_area: f64 = children.iter().map(Area::unsigned_area).sum();
    if children.len() < 2 || (child_area-source_area).abs() > (source_area*1e-10).max(1e-10)
    {
        return Err(BAD_SPLIT);
    }
    for child in children
    {
        split(child,depth+1,output)?;
    }
    Ok(())
}

fn rectangle(x: f64, y: f64, right: f64, top: f64) -> [Point;4]
{
    [[x,y],[right,y],[right,top],[x,top]]
}

/// @brief 분할 조각의 순번과 다음 절단 경계는 부모의 실제 원문 선분 순서를 따른다.
fn align_child(parent: &Polygon<f64>, child: Polygon<f64>) -> (usize,Polygon<f64>)
{
    for (parent_index,edge) in parent.exterior().0.windows(2).enumerate()
    {
        if let Some(child_index) = child.exterior().0.windows(2).position(|segment| shared_edge(edge,segment))
        {
            let mut outer = child.exterior().0[..child.exterior().0.len()-1].to_vec();
            let start = (child_index+1)%outer.len();
            outer.rotate_left(start);
            return (parent_index,Polygon::new(LineString::new(outer),child.interiors().to_vec()));
        }
    }
    (usize::MAX,child)
}

fn shared_edge(edge: &[Coord<f64>], segment: &[Coord<f64>]) -> bool
{
    let dx = edge[1].x-edge[0].x;
    let dy = edge[1].y-edge[0].y;
    let length = dx.hypot(dy);
    if length <= SEGMENT_TOLERANCE_MM
    {
        return false;
    }
    let offsets = [segment[0],segment[1]].map(|point| [point.x-edge[0].x,point.y-edge[0].y]);
    if offsets.iter().any(|&[x,y]| (x*dy-y*dx).abs() > SEGMENT_TOLERANCE_MM*length)
    {
        return false;
    }
    let [first,last] = offsets.map(|[x,y]| (x*dx+y*dy)/length);
    first.max(last).min(length)-first.min(last).max(0.0) > SEGMENT_TOLERANCE_MM
}

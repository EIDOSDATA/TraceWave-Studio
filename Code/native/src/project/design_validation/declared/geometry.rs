//! @brief 원본의 검사 범위에 포함된 실제 도체와 기판 외곽의 해석형 경계다.

use super::boundary::{self, Arc, Curve, Witness, add, norm, sub};
use super::super::{rows, scalar};
use crate::project::drawing::{curve_boolean, edges::{self, Edge, Point}, mechanical::Mechanical, pcb_board};
use crate::project::network_import::quantity::unit_scale;
use crate::{Error, Result};
use serde_json::Value;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const MAX_COORDINATE: f64 = 1e6;
const MIN_FEATURE: f64 = 1e-6;

pub(super) fn measure(document: &Value, raw: &Value, dimension: &str, unit: &str) -> Option<f64>
{
    let value = scalar(document, raw, dimension).ok().flatten()? / unit_scale(unit, dimension)?;
    (value.is_finite() && value.abs() <= MAX_COORDINATE).then_some(value)
}

pub(super) fn mm(document: &Value, value: &Value) -> Option<f64>
{
    measure(document, value, "length", "mm")
}

fn read_measure(document: &Value, raw: &Value, dimension: &str, unit: &str) -> Result<f64>
{
    let value = scalar(document, raw, dimension)?.ok_or(Error::Geometry("검사에 필요한 치수가 미정입니다."))?
        / unit_scale(unit, dimension).ok_or(Error::Unit("검사 단위에서 표현할 수 없는 치수입니다."))?;
    if !value.is_finite() || value.abs() > MAX_COORDINATE
    {
        return Err(Error::Geometry("기본 DRC의 수치 범위를 벗어납니다."));
    }
    Ok(value)
}

fn point(document: &Value, value: &Value) -> Option<Point>
{
    Some([mm(document, &value[0])?, mm(document, &value[1])?])
}

fn vertices(document: &Value, raw: &Value) -> Option<Vec<Point>>
{
    let points = rows(raw);
    if points.len() < 3
    {
        return None;
    }
    points.iter().map(|value| point(document, value)).collect()
}

fn segments(points: &[Point]) -> impl Iterator<Item = Curve>
{
    points.iter().copied().zip(points.iter().copied().cycle().skip(1)).map(|(a,b)| Curve::Segment(a,b))
}

fn inside_loop([x,y]: Point, points: &[Point]) -> bool
{
    let mut inside = false;
    for edge in segments(points)
    {
        if let Curve::Segment(a,b) = edge
        {
            if edge.from_point([x,y]).distance == 0.0
            {
                return true;
            }
            if (a[1] > y) != (b[1] > y) && x < a[0]+(y-a[1])*(b[0]-a[0])/(b[1]-a[1])
            {
                inside = !inside;
            }
        }
    }
    inside
}

enum Fill
{
    Capsule(Point, Point, f64),
    Arc(Arc, f64, Option<[Point; 2]>),
    Annulus(Point, f64, f64),
    Polygon(Vec<Vec<Point>>),
    Cut(Vec<Edge>),
}

impl Fill
{
    fn contains(&self, point: Point) -> bool
    {
        match self
        {
            Self::Capsule(a,b,half) => Curve::Segment(*a,*b).from_point(point).distance <= *half,
            Self::Arc(base,half,ends) =>
            {
                let [x,y] = sub(point,base.center);
                ((x.hypot(y)-base.radius).abs() <= *half && base.accepts(y.atan2(x)))
                    || ends.is_some_and(|[first,last]| norm(sub(point,first)).min(norm(sub(point,last))) <= *half)
            }
            Self::Annulus(center,inner,outer) => (*inner..=*outer).contains(&norm(sub(point,*center))),
            Self::Polygon(loops) => inside_loop(point,&loops[0]) && !loops[1..].iter().any(|loop_| inside_loop(point,loop_)),
            Self::Cut(edges) => edges::inside(edges,point),
        }
    }
}

pub(super) struct Footprint<'a>
{
    pub(super) source: &'a Value,
    pub(super) edges: Vec<Curve>,
    pub(super) width: Option<f64>,
    pub(super) bounds: [f64; 4],
    pub(super) guard: f64,
    fill: Fill,
}

impl<'a> Footprint<'a>
{
    fn new(source: &'a Value, shape: Vec<Curve>, width: Option<f64>, fill: Fill) -> Option<Self>
    {
        let mut extrema = shape.iter().flat_map(|edge| edge.extrema(None));
        let first = extrema.next()?;
        let bounds = extrema.fold([first[0],first[1],first[0],first[1]], |[xmin,ymin,xmax,ymax],[x,y]| {
            [xmin.min(x),ymin.min(y),xmax.max(x),ymax.max(y)]
        });
        let max = bounds.iter().map(|coordinate| coordinate.abs()).fold(1.0,f64::max);
        let guard = (64.0*(max.next_up()-max)).max(1e-12);
        (max <= MAX_COORDINATE).then_some(Self {source, edges: shape, width, bounds, guard, fill})
    }

    pub(super) fn contains(&self, point: Point) -> bool
    {
        self.fill.contains(point)
    }

    pub(super) fn via(&self) -> Option<Arc>
    {
        match self.edges.first()
        {
            Some(Curve::Circular(arc)) if self.source["kind"] == "via" => Some(*arc),
            _ => None,
        }
    }

    pub(super) fn from_geometry(document: &Value, source: &'a Value, mechanical: Option<&Mechanical<'_>>) -> Option<Self>
    {
        Self::read_geometry(document, source, mechanical).ok()
    }

    /// @brief 도체 경계가 미정인 이유를 수량, 지원 범위, 기계 절삭으로 구분한다.
    pub(super) fn read_geometry(document: &Value, source: &'a Value, mechanical: Option<&Mechanical<'_>>) -> Result<Self>
    {
        let length_of = |raw: &Value| read_measure(document, raw, "length", "mm");
        let length = |field: &str| length_of(&source[field]);
        let point_of = |raw: &Value| -> Result<Point> { Ok([length_of(&raw[0])?, length_of(&raw[1])?]) };
        let point = |field: &str| point_of(&source[field]);
        let polygon = |raw: &Value| -> Result<Vec<Point>> { rows(raw).iter().map(point_of).collect() };
        let angle = |field: &str| read_measure(document, &source[field], "angle", "rad");
        let (shape,width,fill) = match source["kind"].as_str().unwrap_or_default()
        {
            "line_path" =>
            {
                let (a,b,width) = (point("start")?,point("end")?,length("width")?);
                let [dx,dy] = sub(b,a);
                let distance = dx.hypot(dy);
                if distance < MIN_FEATURE || width < MIN_FEATURE
                {
                    return Err(Error::Geometry("선의 길이/폭이 기본 DRC 범위보다 작습니다."));
                }
                let (theta,half) = (dy.atan2(dx),width/2.0);
                let normal = [-dy*half/distance,dx*half/distance];
                let cap = |center,start| Curve::Circular(Arc {center,radius:half,start,sweep:PI});
                (vec![Curve::Segment(add(a,normal),add(b,normal)),Curve::Segment(sub(a,normal),sub(b,normal)),
                    cap(a,theta+FRAC_PI_2),cap(b,theta-FRAC_PI_2)],Some(width),Fill::Capsule(a,b,half))
            }
            "arc_path" =>
            {
                let (center,radius,width) = (point("center")?,length("radius")?,length("width")?);
                let (start,sweep) = (angle("start_angle")?,angle("sweep_angle")?);
                let (stop,half) = (start+sweep,width/2.0);
                if width.min(radius-half) < MIN_FEATURE || !(1e-12..=TAU).contains(&sweep.abs())
                {
                    return Err(Error::Geometry("단순 annular 원호의 기본 DRC 범위를 벗어납니다."));
                }
                let base = Arc {center,radius,start:start.min(stop),sweep:sweep.abs()};
                let (first,last) = (base.point(start),base.point(stop));
                let closed = sweep.abs() == TAU;
                if !closed && sweep.abs() > PI && norm(sub(first,last)) <= width
                {
                    return Err(Error::Geometry("원호 끝 cap 자기 중첩은 기본 DRC에서 미평가입니다."));
                }
                let mut shape = vec![Curve::Circular(Arc {radius:radius+half,..base}),Curve::Circular(Arc {radius:radius-half,..base})];
                if !closed
                {
                    let first_start = start+if sweep > 0.0 {PI} else {0.0};
                    let last_start = stop+if sweep > 0.0 {0.0} else {PI};
                    shape.extend([Curve::Circular(Arc {center:first,radius:half,start:first_start,sweep:PI}),
                        Curve::Circular(Arc {center:last,radius:half,start:last_start,sweep:PI})]);
                }
                (shape,Some(width),Fill::Arc(base,half,(!closed).then_some([first,last])))
            }
            "via" =>
            {
                let (center,inner,plating) = (point("center")?,length("finished_hole_diameter")?/2.0,length("plating_thickness")?);
                if inner.min(plating) < MIN_FEATURE
                {
                    return Err(Error::Geometry("비아 치수가 기본 DRC 범위보다 작습니다."));
                }
                let outer = inner+plating;
                (vec![Curve::Circular(Arc::circle(center,outer)),Curve::Circular(Arc::circle(center,inner))],
                    None,Fill::Annulus(center,inner,outer))
            }
            "pad" if source["pad_shape"] == "circle" =>
            {
                let (center,width) = (point("center")?,length_of(&source["size"][0])?);
                if width < MIN_FEATURE
                {
                    return Err(Error::Geometry("패드 치수가 기본 DRC 범위보다 작습니다."));
                }
                (vec![Curve::Circular(Arc::circle(center,width/2.0))],Some(width),Fill::Annulus(center,0.0,width/2.0))
            }
            "pad" =>
            {
                let [cx,cy] = point("center")?;
                let [sx,sy] = point("size")?;
                let width = sx.min(sy);
                if width < MIN_FEATURE
                {
                    return Err(Error::Geometry("패드 치수가 기본 DRC 범위보다 작습니다."));
                }
                let (sin,cos) = angle("rotation")?.sin_cos();
                let (x,y) = (sx/2.0,sy/2.0);
                let vertices = [[-x,-y],[x,-y],[x,y],[-x,y]].map(|[x,y]| [cx+x*cos-y*sin,cy+x*sin+y*cos]);
                (segments(&vertices).collect(),Some(width),Fill::Polygon(vec![vertices.to_vec()]))
            }
            "planar_region" =>
            {
                let mut loops = vec![polygon(&source["outer"])?];
                for hole in rows(&source["holes"])
                {
                    loops.push(polygon(hole)?);
                }
                let width = rectangular_width(&loops);
                (loops.iter().flat_map(|loop_| segments(loop_)).collect(),width,Fill::Polygon(loops))
            }
            _ => return Err(Error::Unsupported("검사할 수 없는 도체 형식입니다.")),
        };
        let shape = Self::new(source,shape,width,fill)
            .ok_or(Error::Geometry("기본 DRC의 실제 경계 좌표 범위를 벗어납니다."))?;
        if let Some(mechanical) = mechanical
        {
            return shape.after_cuts(mechanical)?.ok_or(Error::Unsupported(
                "기계 절삭으로 나뉜 한 원본의 여러 도체 섬은 객체 단위 연결 검사에서 미평가입니다."));
        }
        Ok(shape)
    }

    pub(super) fn from_pcb_feature(document: &Value, source: &'a Value, raw: &Value) -> Result<Self>
    {
        let projected = pcb_board::profile_shape(document,raw)?;
        let edges = pcb_board::boundary(&projected,0.0)?.into_iter().flatten().collect();
        Self::from_closed(source,edges).ok_or(Error::Geometry("검사할 PCB 경계가 유효하지 않습니다."))
    }

    fn from_closed(source: &'a Value, edges: Vec<Edge>) -> Option<Self>
    {
        let shape = edges.iter().copied().map(Curve::from_edge).collect();
        Self::new(source,shape,None,Fill::Cut(edges))
    }

    /// @brief 접촉하는 절삭만 적용하고 분리된 도체를 하나의 연결로 계산하지 않는다.
    fn after_cuts(self, mechanical: &Mechanical<'_>) -> Result<Option<Self>>
    {
        let mut budget = 200000;
        let mut cutters = Vec::new();
        for cut in mechanical.cutters()
        {
            let Some(cutter) = Self::from_closed(self.source,cut.to_vec()) else
            {
                return Ok(None);
            };
            let guard = self.guard.max(cutter.guard);
            let (a,b) = (self.bounds,cutter.bounds);
            let lower = (a[0]-b[2]).max(b[0]-a[2]).max(a[1]-b[3]).max(b[1]-a[3]);
            if lower <= guard && self.separation(&cutter,&mut budget)?.distance <= guard
            {
                cutters.push(cut);
            }
        }
        if cutters.is_empty()
        {
            return Ok(Some(self));
        }
        let mut loops = vec![self.edges.iter().map(|edge| edge.as_edge()).collect()];
        for cut in cutters
        {
            loops = curve_boolean::difference(&loops,cut)?;
        }
        if loops.iter().filter(|boundary| signed_area(boundary) > 0.0).count() != 1
        {
            return Ok(None);
        }
        Ok(Self::from_closed(self.source,loops.into_iter().flatten().collect()))
    }

    /// @brief 거리 계산 예산과 실제 재료 내부 포함을 함께 확인한다.
    pub(super) fn separation(&self, other: &Self, budget: &mut usize) -> Result<Witness>
    {
        *budget = budget.checked_sub(self.edges.len().saturating_mul(other.edges.len()))
            .ok_or(Error::Resource("기본 DRC 경계쌍 계산 예산을 초과했습니다."))?;
        let nearest = self.edges.iter().flat_map(|&a| other.edges.iter().map(move |&b| boundary::separation(a,b)))
            .min_by(|a,b| a.distance.total_cmp(&b.distance)).expect("검사 경계는 비어 있지 않습니다.");
        for (shape, target) in [(self,other),(other,self)]
        {
            for edge in &shape.edges
            {
                let probe = edge.extrema(None).next().expect("경계의 끝점이 필요합니다.");
                if target.contains(probe)
                {
                    return Ok(Witness::overlap(probe));
                }
            }
        }
        Ok(nearest)
    }
}

fn rectangular_width(loops: &[Vec<Point>]) -> Option<f64>
{
    let points = &loops[0];
    if loops.len() != 1 || points.len() != 4 || segments(points)
        .any(|edge| matches!(edge,Curve::Segment(a,b) if a[0] != b[0] && a[1] != b[1]))
    {
        return None;
    }
    Some([0,1].map(|axis| {
        let (low,high) = points.iter().map(|p| p[axis]).fold((f64::INFINITY,f64::NEG_INFINITY),
            |(low,high),value| (low.min(value),high.max(value)));
        high-low
    }).into_iter().fold(f64::INFINITY,f64::min))
}

fn signed_area(edges: &[Edge]) -> f64
{
    edges.iter().map(|edge| match edge
    {
        Edge::Line {start:[x,y],end:[u,v]} => (x*v-y*u)/2.0,
        Edge::Arc {center:[x,y],radius,start,sweep} =>
        {
            let (start,sweep) = (start.to_radians(),sweep.to_radians());
            let stop = start+sweep;
            (radius*x*(stop.sin()-start.sin())-radius*y*(stop.cos()-start.cos())+radius*radius*sweep)/2.0
        }
    }).sum()
}

pub(super) enum Board
{
    Rectangle(f64,f64),
    Polygon(Vec<Point>),
    Circle(Point,f64),
}

impl Board
{
    pub(super) fn read(document: &Value) -> Option<Self>
    {
        let row = &document["board"]["outline"];
        match row["kind"].as_str()?
        {
            "rectangle" => Some(Self::Rectangle(mm(document,&row["width"])?,mm(document,&row["height"])?)),
            "polygon" => Some(Self::Polygon(vertices(document,&row["outer"])?)),
            "circle" => Some(Self::Circle(point(document,&row["center"])?,mm(document,&row["radius"])?)),
            _ => None,
        }
    }

    /// @brief 기판 바깥의 음수 여유와 원호 극값을 읽고 접한 다각형은 보류한다.
    pub(super) fn clearance(&self, shape: &Footprint<'_>) -> Option<(f64,Point)>
    {
        let points = || shape.edges.iter().flat_map(|edge| edge.extrema(None));
        match self
        {
            Self::Rectangle(width,height) => points().map(|[x,y]| (x.min(y).min(width-x).min(height-y),[x,y]))
                .min_by(|a,b| a.0.total_cmp(&b.0)),
            Self::Polygon(vertices) =>
            {
                let nearest = shape.edges.iter().flat_map(|&edge| segments(vertices).map(move |border| boundary::separation(edge,border)))
                    .min_by(|a,b| a.distance.total_cmp(&b.distance))?;
                if points().any(|p| !inside_loop(p,vertices))
                {
                    return Some((-nearest.distance.max(MIN_FEATURE),nearest.left));
                }
                (nearest.distance != 0.0).then_some((nearest.distance,nearest.left))
            }
            Self::Circle(center,radius) => shape.edges.iter().flat_map(|edge| edge.extrema(Some(*center)))
                .map(|p| (radius-norm(sub(p,*center)),p)).min_by(|a,b| a.0.total_cmp(&b.0)),
        }
    }
}

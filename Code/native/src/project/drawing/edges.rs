//! @brief 기술 도면에서 해석형 선과 원호로 원본 평면 경계를 구성한다.

use crate::{Error, Result};
use serde_json::{Value, json};

pub(in crate::project) type Point = [f64;2];

#[derive(Clone, Copy, PartialEq)]
pub(in crate::project) enum Edge
{
    Line {start:Point,end:Point},
    Arc {center:Point,radius:f64,start:f64,sweep:f64},
}

impl Edge
{
    /// @brief 실제 유한 선 또는 원호까지의 최소 거리를 계산한다.
    pub(super) fn distance(self, [x,y]: Point) -> f64
    {
        let distance = |[px,py]: Point| (x-px).hypot(y-py);
        match self
        {
            Self::Line {start:[ax,ay],end:[bx,by]} =>
            {
                let (dx,dy) = (bx-ax,by-ay);
                let squared = dx*dx+dy*dy;
                let t = if squared == 0.0 {0.0} else {(((x-ax)*dx+(y-ay)*dy)/squared).clamp(0.0,1.0)};
                distance([ax+t*dx,ay+t*dy])
            }
            Self::Arc {center:[cx,cy],radius,start,sweep} =>
            {
                let angle = (y-cy).atan2(x-cx).to_degrees();
                let delta = ((angle-start)*sweep.signum()).rem_euclid(360.0);
                if delta <= sweep.abs()
                {
                    (distance([cx,cy])-radius).abs()
                }
                else
                {
                    distance(polar([cx,cy],radius,start)).min(distance(polar([cx,cy],radius,start+sweep)))
                }
            }
        }
    }

    /// @brief 수평 반직선과 경계의 교점을 끝점이 중복되지 않게 기록한다.
    pub(super) fn horizontal_crossings(self, y: f64) -> impl Iterator<Item=f64>
    {
        match self
        {
            Self::Line {start:a,end:b} if (a[1] > y) != (b[1] > y) =>
            {
                [Some(a[0]+(y-a[1])*(b[0]-a[0])/(b[1]-a[1])),None]
            }
            Self::Arc {center:[cx,cy],radius,start,sweep} if ((y-cy)/radius).abs() < 1.0 =>
            {
                let angle = ((y-cy)/radius).asin().to_degrees();
                [angle,180.0-angle].map(|angle| crosses(angle,start,sweep).then(|| cx+radius*angle.to_radians().cos()))
            }
            _ => [None,None],
        }.into_iter().flatten()
    }

    /// @brief 종이 축척과 뒤면 반전을 원호의 방향에도 적용한다.
    pub(super) fn paper(&self, center: Point, scale: f64, mirror: bool) -> Value
    {
        let side = if mirror {-1.0} else {1.0};
        let transform = |[x,y]: Point| [center[0]+scale*x*side,center[1]+scale*y];
        match *self
        {
            Self::Line {start,end} => json!({"kind":"line","start":transform(start),"end":transform(end)}),
            Self::Arc {center,radius,start,sweep} => json!({"kind":"arc","center":transform(center),"radius":radius*scale,
                "start_deg":if mirror {180.0-start} else {start},"sweep_deg":sweep*side}),
        }
    }
}

pub(in crate::project) fn outline(board: &Value) -> Result<([f64;4],Vec<Edge>)>
{
    match board["kind"].as_str()
    {
        Some("circle") =>
        {
            let center = point(&board["center"])?;
            let radius = positive(&board["radius"])?;
            let [x,y] = center;
            Ok(([x-radius,y-radius,x+radius,y+radius],vec![arc(center,radius,0.0,360.0)]))
        }
        Some("polygon") =>
        {
            let vertices = points(&board["outer"])?;
            let [low,high] = vertices.iter().fold([vertices[0];2], |[low,high], &[x,y]| {
                [[low[0].min(x),low[1].min(y)],[high[0].max(x),high[1].max(y)]]
            });
            Ok(([low[0],low[1],high[0],high[1]],polygon(&vertices)))
        }
        None if board.is_object() =>
        {
            let w = positive(&board["width"])?;
            let h = positive(&board["height"])?;
            Ok(([0.0,0.0,w,h],polygon(&[[0.0,0.0],[w,0.0],[w,h],[0.0,h]])))
        }
        _ => Err(Error::Geometry("저장 개정에 도면으로 표시할 기판 외곽이 필요합니다.")),
    }
}

pub(in crate::project) fn shape(row: &Value) -> Result<Vec<Vec<Edge>>>
{
    match row["kind"].as_str()
    {
        Some("line_path") =>
        {
            let a = point(&row["start"])?;
            let b = point(&row["end"])?;
            let [dx,dy] = [b[0]-a[0],b[1]-a[1]];
            if dx.hypot(dy) < 1e-5
            {
                return Err(Error::Geometry("길이가 없는 선은 도면으로 출력할 수 없습니다."));
            }
            let radius = positive(&row["width"])?/2.0;
            Ok(vec![capsule(a,b,radius,dy.atan2(dx).to_degrees())])
        }
        Some("arc_path") => arc_outline(row),
        Some("pad") =>
        {
            let center = point(&row["center"])?;
            let [w,h] = point(&row["size"])?;
            if w <= 0.0 || h <= 0.0
            {
                return Err(Error::Geometry("패드의 폭과 높이는 양수여야 합니다."));
            }
            match row["pad_shape"].as_str()
            {
                Some("circle") if w == h => Ok(vec![vec![arc(center,w/2.0,0.0,360.0)]]),
                Some("rectangle") =>
                {
                    let half = [w/2.0,h/2.0];
                    let (sin,cos) = number(&row["rotation"])?.to_radians().sin_cos();
                    let vertices = [[-half[0],-half[1]],[half[0],-half[1]],[half[0],half[1]],[-half[0],half[1]]].map(|[x,y]| {
                        [center[0]+x*cos-y*sin,center[1]+x*sin+y*cos]
                    });
                    Ok(vec![polygon(&vertices)])
                }
                _ => Err(Error::Geometry("도면으로 출력할 패드의 형상과 지름을 확인할 수 없습니다.")),
            }
        }
        Some("planar_region") =>
        {
            let mut loops = vec![polygon(&points(&row["outer"])?)];
            for hole in row["holes"].as_array().ok_or(Error::Geometry("도체 영역의 안쪽 경계가 유효하지 않습니다."))?
            {
                loops.push(polygon(&points(hole)?));
            }
            Ok(loops)
        }
        _ => Err(Error::Unsupported("선택한 층의 도형은 이 기술 도면에서 표시할 수 없습니다.")),
    }
}

fn arc_outline(row: &Value) -> Result<Vec<Vec<Edge>>>
{
    let center = point(&row["center"])?;
    let radius = positive(&row["radius"])?;
    let half = positive(&row["width"])?/2.0;
    let start = number(&row["start_angle"])?;
    let sweep = number(&row["sweep_angle"])?;
    if !(1e-5..=360.0).contains(&sweep.abs()) || radius-half < 1e-5
    {
        return Err(Error::Geometry("원호의 반지름 또는 회전량이 도면 범위를 벗어났습니다."));
    }
    if sweep.abs() == 360.0
    {
        return Ok(vec![vec![arc(center,radius+half,0.0,360.0)],vec![arc(center,radius-half,0.0,360.0)]]);
    }
    if sweep.abs() > 180.0 && radius*((360.0-sweep.abs())/2.0).to_radians().sin() <= half
    {
        return Err(Error::Geometry("둥근 끝단이 겹치는 원호의 폐곡선을 만들 수 없습니다."));
    }
    let (start,sweep) = if sweep < 0.0 {(start+sweep,-sweep)} else {(start,sweep)};
    let end = start+sweep;
    Ok(vec![vec![arc(center,radius+half,start,sweep),arc(polar(center,radius,end),half,end,180.0),
        arc(center,radius-half,end,-sweep),arc(polar(center,radius,start),half,start+180.0,180.0)]])
}

/// @brief 중심선 양단을 반원으로 연결한 정확한 슬롯 경계를 만든다.
pub(super) fn capsule(a: Point, b: Point, radius: f64, angle: f64) -> Vec<Edge>
{
    vec![line(polar(a,radius,angle-90.0),polar(b,radius,angle-90.0)),arc(b,radius,angle-90.0,180.0),
        line(polar(b,radius,angle+90.0),polar(a,radius,angle+90.0)),arc(a,radius,angle+90.0,180.0)]
}

/// @brief 닫힌 경계의 수평 교차를 세어 점이 채워진 재료에 있는지 확인한다.
pub(in crate::project) fn inside(edges: &[Edge], [x,y]: Point) -> bool
{
    let crossings: usize = edges.iter().map(|&edge| {
        if let Edge::Arc {center:[cx,cy],radius,sweep,..} = edge
            && sweep.abs() == 360.0
        {
            return usize::from((x-cx).hypot(y-cy) < radius);
        }
        edge.horizontal_crossings(y).filter(|&intersection| x < intersection).count()
    }).sum();
    !crossings.is_multiple_of(2)
}

pub(in crate::project) fn polar([x,y]: Point, radius: f64, angle: f64) -> Point
{
    let (sin,cos) = angle.to_radians().sin_cos();
    [x+radius*cos,y+radius*sin]
}

pub(in crate::project) fn polygon(vertices: &[Point]) -> Vec<Edge>
{
    vertices.iter().zip(vertices.iter().cycle().skip(1)).map(|(&start,&end)| line(start,end)).collect()
}

fn line(start: Point, end: Point) -> Edge
{
    Edge::Line {start,end}
}

pub(in crate::project) fn arc(center: Point, radius: f64, start: f64, sweep: f64) -> Edge
{
    Edge::Arc {center,radius,start,sweep}
}

pub(super) fn points(value: &Value) -> Result<Vec<Point>>
{
    value.as_array().filter(|rows| rows.len() >= 3).ok_or(Error::Geometry("도면에는 경계 꼭짓점이 세 개 이상 있어야 합니다."))?
        .iter().map(point).collect()
}

pub(in crate::project) fn point(value: &Value) -> Result<Point>
{
    if !value.as_array().is_some_and(|coordinates| coordinates.len() == 2)
    {
        return Err(Error::Geometry("도면의 평면 좌표 두 개가 필요합니다."));
    }
    Ok([number(&value[0])?,number(&value[1])?])
}

pub(super) fn number(value: &Value) -> Result<f64>
{
    value.as_f64().filter(|number| number.is_finite() && number.abs() <= 1e6)
        .ok_or(Error::Geometry("도면 좌표와 치수는 유한한 밀리미터 값이어야 합니다."))
}

pub(in crate::project) fn positive(value: &Value) -> Result<f64>
{
    let value = number(value)?;
    if value <= 0.0
    {
        return Err(Error::Geometry("도면 치수는 양수여야 합니다."));
    }
    Ok(value)
}

/// @brief 원호가 교차할 때 반직선 위쪽에 속하는 끝점만 포함한다.
fn crosses(angle: f64, start: f64, sweep: f64) -> bool
{
    const ANGLE_EPSILON_DEG: f64 = 1e-9;
    let direction = sweep.signum();
    let sweep = sweep.abs();
    if sweep == 360.0
    {
        return true;
    }
    let delta = ((angle-start)*direction).rem_euclid(360.0);
    let stride = angle.to_radians().cos()*direction;
    if delta <= ANGLE_EPSILON_DEG || delta >= 360.0-ANGLE_EPSILON_DEG
    {
        stride > 0.0
    }
    else if (delta-sweep).abs() <= ANGLE_EPSILON_DEG
    {
        stride < 0.0
    }
    else
    {
        delta < sweep
    }
}

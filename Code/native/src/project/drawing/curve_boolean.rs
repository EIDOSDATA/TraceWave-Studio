//! @brief 선과 원호를 근사하지 않고 닫힌 평면 경계의 차집합을 계산한다.

use super::edges::{self, Edge, Point};
use crate::{Error, Result};
use std::collections::BTreeMap;

pub(in crate::project) const TOLERANCE_MM: f64 = 1e-8;
const MAX_PAIRS: usize = 1_000_000;
const MAX_EDGES: usize = 4096;

fn add(a: Point, b: Point) -> Point
{
    [a[0]+b[0],a[1]+b[1]]
}

fn subtract(a: Point, b: Point) -> Point
{
    [a[0]-b[0],a[1]-b[1]]
}

fn dot(a: Point, b: Point) -> f64
{
    a[0]*b[0]+a[1]*b[1]
}

fn cross(a: Point, b: Point) -> f64
{
    a[0]*b[1]-a[1]*b[0]
}

fn length([x,y]: Point) -> f64
{
    x.hypot(y)
}

fn ulp(value: f64) -> f64
{
    value.abs().next_up()-value.abs()
}

fn normalized_start(angle: f64) -> f64
{
    angle-(angle/360.0).round_ties_even()*360.0
}

pub(in crate::project) fn position(edge: Edge, t: f64) -> Point
{
    match edge
    {
        Edge::Line {start,end} => add(start,subtract(end,start).map(|value| t*value)),
        Edge::Arc {center,radius,start,sweep} => edges::polar(center,radius,normalized_start(start)+t*sweep),
    }
}

pub(in crate::project) fn span(edge: Edge) -> f64
{
    match edge
    {
        Edge::Line {start,end} => length(subtract(end,start)),
        Edge::Arc {radius,sweep,..} => radius*sweep.abs().to_radians(),
    }
}

/// @brief 무한 직선과 원의 교점을 실제 선분과 원호의 매개 범위에 한정한다.
pub(in crate::project) fn parameter(edge: Edge, point: Point) -> Result<Option<f64>>
{
    let distance = span(edge);
    if distance <= TOLERANCE_MM
    {
        return Err(Error::Geometry("길이가 없는 도면 경계는 절삭할 수 없습니다."));
    }
    let t = match edge
    {
        Edge::Line {start,end} =>
        {
            let direction = subtract(end,start);
            dot(subtract(point,start),direction)/dot(direction,direction)
        }
        Edge::Arc {center,radius,start,sweep} =>
        {
            let [x,y] = subtract(point,center);
            let angle = y.atan2(x).to_degrees();
            let delta = ((angle-normalized_start(start))*sweep.signum()).rem_euclid(360.0);
            if 360.0-delta <= (TOLERANCE_MM/radius).to_degrees()
            {
                0.0
            }
            else
            {
                delta/sweep.abs()
            }
        }
    };
    let epsilon = TOLERANCE_MM/distance;
    Ok((-epsilon..=1.0+epsilon).contains(&t).then(|| t.clamp(0.0,1.0)))
}

/// @brief 원래의 두 경계에 모두 속하는 교점만 분할 위치로 사용한다.
pub(in crate::project) fn intersections(first: Edge, second: Edge) -> Result<Vec<[f64;2]>>
{
    let points = match (first,second)
    {
        (Edge::Line {start:a,end:b},Edge::Line {start:c,end:d}) =>
        {
            let (u,v,w) = (subtract(b,a),subtract(d,c),subtract(c,a));
            let determinant = cross(u,v);
            let epsilon = 32.0*ulp((u[0]*v[1]).abs().max((u[1]*v[0]).abs()).max(1.0));
            if determinant.abs() <= epsilon
            {
                if cross(w,u).abs() <= TOLERANCE_MM*length(u)
                    && (parameter(first,c)?.is_some() || parameter(first,d)?.is_some()
                        || parameter(second,a)?.is_some() || parameter(second,b)?.is_some())
                {
                    return Err(Error::Unsupported("동일 직선에서 겹치거나 접한 절삭 경계입니다."));
                }
                return Ok(Vec::new());
            }
            let t = cross(w,v)/determinant;
            [Some(add(a,u.map(|coordinate| t*coordinate))),None]
        }
        (Edge::Line {start,end},Edge::Arc {center,radius,..}) | (Edge::Arc {center,radius,..},Edge::Line {start,end}) =>
        {
            let (u,v) = (subtract(end,start),subtract(start,center));
            let squared_length = dot(u,u);
            if squared_length <= TOLERANCE_MM*TOLERANCE_MM
            {
                return Err(Error::Geometry("길이가 없는 절삭 경계입니다."));
            }
            let closest = -dot(u,v)/squared_length;
            let offset = add(v,u.map(|coordinate| closest*coordinate));
            let squared_distance = dot(offset,offset);
            let height = radius*radius-squared_distance;
            if height < -64.0*ulp((radius*radius).max(squared_distance))
            {
                return Ok(Vec::new());
            }
            let root = (height.max(0.0)/squared_length).sqrt();
            [closest-root,closest+root].map(|t| Some(add(start,u.map(|coordinate| t*coordinate))))
        }
        (Edge::Arc {center:a,radius:r,..},Edge::Arc {center:b,radius:s,..}) =>
        {
            let direction = subtract(b,a);
            let distance = length(direction);
            if distance <= TOLERANCE_MM
            {
                if (r-s).abs() <= TOLERANCE_MM
                {
                    return Err(Error::Unsupported("일치하는 원호 절삭 경계입니다."));
                }
                return Ok(Vec::new());
            }
            if distance > r+s+TOLERANCE_MM || distance < (r-s).abs()-TOLERANCE_MM
            {
                return Ok(Vec::new());
            }
            let along = ((r-s)*(r+s)+distance*distance)/(2.0*distance);
            let height = r*r-along*along;
            if height < -64.0*ulp((r*r).max(along*along).max(1.0))
            {
                return Ok(Vec::new());
            }
            let [x,y] = direction.map(|coordinate| coordinate/distance);
            let height = height.max(0.0).sqrt();
            [-1.0,1.0].map(|sign| Some([a[0]+along*x-sign*height*y,a[1]+along*y+sign*height*x]))
        }
    };
    let mut result = Vec::new();
    for point in points.into_iter().flatten()
    {
        if let (Some(a),Some(b)) = (parameter(first,point)?,parameter(second,point)?)
        {
            result.push([a,b]);
        }
    }
    if let [[a,_],[b,_]] = result.as_slice()
        && length(subtract(position(first,*a),position(first,*b))) <= TOLERANCE_MM
    {
        return Err(Error::Unsupported("접하는 선과 원호의 재료 경계를 유일하게 정할 수 없습니다."));
    }
    Ok(result)
}

pub(in crate::project) fn piece(edge: Edge, start: f64, end: f64) -> Edge
{
    match edge
    {
        Edge::Line {..} => Edge::Line {start:position(edge,start),end:position(edge,end)},
        Edge::Arc {center,radius,start:angle,sweep} => edges::arc(center,radius,normalized_start(angle)+start*sweep,(end-start)*sweep),
    }
}

/// @brief 재료가 경계의 왼쪽에 오도록 필요한 조각만 유지한다.
fn material_edge(edge: Edge, start: f64, end: f64, subject: &[Edge], cutter: &[Edge]) -> Result<Option<Edge>>
{
    let point = position(edge,(start+end)/2.0);
    let tangent = match edge
    {
        Edge::Line {start,end} => subtract(end,start),
        Edge::Arc {center,sweep,..} =>
        {
            let [x,y] = subtract(point,center);
            [-y*sweep.signum(),x*sweep.signum()]
        }
    };
    let distance = length(tangent);
    if distance <= TOLERANCE_MM
    {
        return Err(Error::Geometry("퇴화한 도면 절삭 경계입니다."));
    }
    let offset = (2e-7_f64).max(64.0*ulp(point[0]).max(ulp(point[1])));
    let normal = [-tangent[1]/distance*offset,tangent[0]/distance*offset];
    let in_material = |point| edges::inside(subject,point) && !edges::inside(cutter,point);
    let left = in_material(add(point,normal));
    let right = in_material(subtract(point,normal));
    Ok(match (left,right)
    {
        (true,false) => Some(piece(edge,start,end)),
        (false,true) => Some(piece(edge,end,start)),
        _ => None,
    })
}

fn grid(point: Point) -> [i64;2]
{
    point.map(|value| (value/TOLERANCE_MM).floor() as i64)
}

/// @brief 끝점의 유일한 순환 연결을 확인해 닫힌 경계를 재구성한다.
fn closed_boundaries(boundaries: &[Edge]) -> Result<Vec<Vec<Edge>>>
{
    let mut by_start = BTreeMap::<_,Vec<usize>>::new();
    for (index,&edge) in boundaries.iter().enumerate()
    {
        by_start.entry(grid(position(edge,0.0))).or_default().push(index);
    }
    let mut incoming = vec![0;boundaries.len()];
    let mut following = Vec::with_capacity(boundaries.len());
    for &edge in boundaries
    {
        let end = position(edge,1.0);
        let [x,y] = grid(end);
        let mut matches = (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| [x+dx,y+dy]))
            .filter_map(|key| by_start.get(&key)).flatten().copied()
            .filter(|&index| length(subtract(position(boundaries[index],0.0),end)) <= TOLERANCE_MM);
        let destination = matches.next().filter(|_| matches.next().is_none())
            .ok_or(Error::Unsupported("절삭 경계의 다음 끝점이 유일하지 않습니다."))?;
        following.push(destination);
        incoming[destination] += 1;
    }
    if incoming.iter().any(|&count| count != 1)
    {
        return Err(Error::Unsupported("절삭 경계에 분기 또는 끊김이 있습니다."));
    }
    let mut visited = vec![false;boundaries.len()];
    let mut loops = Vec::new();
    for origin in 0..boundaries.len()
    {
        if visited[origin]
        {
            continue;
        }
        let mut current = origin;
        let mut boundary = Vec::new();
        while !visited[current]
        {
            visited[current] = true;
            boundary.push(boundaries[current]);
            current = following[current];
        }
        loops.push(boundary);
    }
    Ok(loops)
}

/// @brief 원래 재료와 절삭 경계의 교점에서 분할하여 재료의 차집합을 만든다.
pub(in crate::project) fn difference(subject: &[Vec<Edge>], cutter: &[Edge]) -> Result<Vec<Vec<Edge>>>
{
    let subject = subject.iter().flatten().copied().collect::<Vec<_>>();
    if subject.len().saturating_mul(cutter.len()) > MAX_PAIRS || subject.len()+cutter.len() > MAX_EDGES
    {
        return Err(Error::Resource("해석형 도면 절삭의 교점 계산 범위를 초과했습니다."));
    }
    let mut splits = vec![vec![0.0,1.0];subject.len()+cutter.len()];
    for (i,&a) in subject.iter().enumerate()
    {
        for (j,&b) in cutter.iter().enumerate()
        {
            for [first,second] in intersections(a,b)?
            {
                splits[i].push(first);
                splits[subject.len()+j].push(second);
            }
        }
    }
    let mut boundaries = Vec::new();
    for (&edge,values) in subject.iter().chain(cutter).zip(&mut splits)
    {
        let distance = span(edge);
        values.sort_by(f64::total_cmp);
        values.dedup_by(|later,earlier| (*later-*earlier)*distance <= TOLERANCE_MM);
        for pair in values.windows(2)
        {
            if let Some(boundary) = material_edge(edge,pair[0],pair[1],&subject,cutter)?
            {
                boundaries.push(boundary);
                if boundaries.len() > MAX_EDGES
                {
                    return Err(Error::Resource("절삭 후 도면 경계 수를 초과했습니다."));
                }
            }
        }
    }
    closed_boundaries(&boundaries)
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 구멍 절삭, 분리된 재료와 접촉 차단에서 원호를 보존한다.
    #[test]
    fn keeps_curved_cutouts_and_rejects_tangency()
    {
        let subject = vec![edges::polygon(&[[-4.0,-1.0],[4.0,-1.0],[4.0,1.0],[-4.0,1.0]])];
        let split = difference(&subject,&[edges::arc([0.0,0.0],2.0,0.0,360.0)]).unwrap();
        assert_eq!(split.len(),2);
        assert!(split.iter().all(|boundary| boundary.iter().any(|edge| matches!(edge,Edge::Arc {sweep,..} if *sweep < 0.0))));
        let internal = difference(&subject,&[edges::arc([0.0,0.0],0.5,0.0,360.0)]).unwrap();
        assert!(matches!(internal[1][0],Edge::Arc {sweep,..} if sweep == -360.0));
        assert!(matches!(difference(&subject,&[edges::arc([0.0,0.0],1.0,0.0,360.0)]),Err(Error::Unsupported(_))));
        assert!(difference(&subject,&[edges::arc([0.0,0.0],5.0,0.0,360.0)]).unwrap().is_empty());
    }
}

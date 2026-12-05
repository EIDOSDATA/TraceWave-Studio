//! @brief KiCad 초기 채움의 직선 조각을 1 nm 격자에서 구멍과 분리 영역을 보존해 만든다.

use super::{Edge, edges};
use crate::{Error, Result};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const CHORD_MM: f64 = 1e-5;
pub(super) const QUANTUM_MM: f64 = 1e-6;
const UNITS: f64 = 1_000_000.0;
const MAX_VERTICES: usize = 65_536;
const MAX_COMPARISONS: usize = 1_000_000;

type Point = [f64;2];
type GridPoint = [i64;2];

pub(super) struct Pieces
{
    pub polygons: Vec<Vec<Point>>,
    pub boundary_vertices: usize,
    pub material_mm2: f64,
}

/// @brief 곡선은 초기 표시 자료에만 현 오차 이내로 분할하고 원래 zone 경계는 따로 둔다.
pub(super) fn partition(loops: &[Vec<Edge>]) -> Result<Pieces>
{
    let mut levels = BTreeSet::new();
    let mut spans = Vec::new();
    let mut used = 0;
    for edges in loops
    {
        let boundary = polygonize(edges,&mut used)?;
        levels.extend(boundary.iter().map(|point| point[1]));
        spans.extend(boundary.iter().copied().zip(boundary.iter().copied().cycle().skip(1)).filter_map(|(a,b)| {
            if a[1] < b[1] {Some(Span {from:a,to:b})}
            else if a[1] > b[1] {Some(Span {from:b,to:a})}
            else {None}
        }));
    }
    let (polygons,material_mm2) = sweep(spans,&levels.into_iter().collect::<Vec<_>>())?;
    if polygons.is_empty()
    {
        return Err(Error::Geometry("KiCad 초기 채움에 실제 재료 영역이 필요합니다."));
    }
    Ok(Pieces {polygons,boundary_vertices:used,material_mm2})
}

fn polygonize(edges: &[Edge], total: &mut usize) -> Result<Vec<GridPoint>>
{
    let mut output = Vec::new();
    for edge in edges
    {
        match *edge
        {
            Edge::Line {start,..} => push(&mut output,start,total)?,
            Edge::Arc {center,radius,start,sweep} =>
            {
                let angle = 4.0*(CHORD_MM/(2.0*radius)).sqrt().min(1.0).asin();
                let minimum = if sweep.abs() == 360.0 {3.0} else {1.0};
                let points = (sweep.abs().to_radians()/angle).ceil().max(minimum);
                if !points.is_finite() || points > (MAX_VERTICES-*total) as f64
                {
                    return Err(Error::Resource("KiCad 초기 채움의 곡선 꼭짓점이 상한을 초과했습니다."));
                }
                let count = points as usize;
                for step in 0..count
                {
                    let angle = start+sweep*step as f64/points;
                    push(&mut output,edges::polar(center,radius,angle),total)?;
                }
            }
        }
    }
    if output.len() > 1 && output.first() == output.last()
    {
        output.pop();
    }
    if output.len() < 3 || area(&output) == 0
    {
        return Err(Error::Geometry("KiCad 초기 채움의 경계에 면적이 있는 꼭짓점이 필요합니다."));
    }
    Ok(output)
}

fn push(output: &mut Vec<GridPoint>, point: Point, total: &mut usize) -> Result<()>
{
    if *total >= MAX_VERTICES
    {
        return Err(Error::Resource("KiCad 초기 채움의 꼭짓점이 상한을 초과했습니다."));
    }
    if point.iter().any(|value| !value.is_finite() || value.abs() > 1e6)
    {
        return Err(Error::Resource("KiCad 초기 채움의 좌표가 유한 범위를 벗어났습니다."));
    }
    *total += 1;
    let point = point.map(|value| (value*UNITS).round_ties_even() as i64);
    if output.last() != Some(&point)
    {
        output.push(point);
    }
    Ok(())
}

#[derive(Clone,Copy)]
struct Span
{
    from: GridPoint,
    to: GridPoint,
}

impl Span
{
    fn x_at(self, y: f64) -> f64
    {
        self.from[0] as f64+(y-self.from[1] as f64)*(self.to[0]-self.from[0]) as f64/(self.to[1]-self.from[1]) as f64
    }
}

/// @brief 유한 높이 구간을 훑어 짝수-홀수 경계 사이의 실제 재료만 사다리꼴로 분리한다.
fn sweep(mut spans: Vec<Span>, levels: &[i64]) -> Result<(Vec<Vec<Point>>,f64)>
{
    spans.sort_by_key(|side| side.from[1]);
    let mut cursor = 0;
    let mut active = Vec::<usize>::new();
    let mut budget = 0;
    let mut bands = Vec::<[(i64,[i64;2]);2]>::new();
    let mut previous = BTreeMap::<(usize,usize),usize>::new();
    for limits in levels.windows(2)
    {
        let (low,high) = (limits[0],limits[1]);
        active.retain(|&index| spans[index].to[1] > low);
        while spans.get(cursor).is_some_and(|span| span.from[1] <= low)
        {
            active.push(cursor);
            cursor += 1;
        }
        budget += active.len();
        if budget > MAX_COMPARISONS
        {
            return Err(Error::Resource("KiCad 초기 채움의 경계 비교가 상한을 초과했습니다."));
        }
        if !active.len().is_multiple_of(2)
        {
            return Err(Error::Geometry("KiCad 초기 채움의 경계가 닫히지 않았습니다."));
        }
        let middle = (low as f64+high as f64)/2.0;
        active.sort_by(|&left,&right| spans[left].x_at(middle).total_cmp(&spans[right].x_at(middle)));
        let boundaries = active.iter().map(|&index| {
            let span = spans[index];
            [span.x_at(low as f64).round_ties_even() as i64,span.x_at(high as f64).round_ties_even() as i64]
        }).collect::<Vec<_>>();
        if boundaries.windows(2).any(|pair| pair[0][0] > pair[1][0] || pair[0][1] > pair[1][1])
        {
            return Err(Error::Geometry("KiCad 초기 채움의 경계가 교차합니다."));
        }
        for (pair,sides) in boundaries.chunks_exact(2).zip(active.chunks_exact(2))
        {
            let bottom = [pair[0][0],pair[1][0]];
            let top = [pair[0][1],pair[1][1]];
            if bottom[0] == bottom[1] && top[0] == top[1]
            {
                continue;
            }
            let key = (sides[0],sides[1]);
            if let Some(&index) = previous.get(&key)
            {
                let previous_top = &mut bands[index][1];
                if *previous_top == (low,bottom)
                {
                    *previous_top = (high,top);
                    continue;
                }
            }
            if bands.len() >= MAX_VERTICES/3
            {
                return Err(Error::Resource("KiCad 초기 채움의 분할 조각 수가 상한을 초과했습니다."));
            }
            previous.insert(key,bands.len());
            bands.push([(low,bottom),(high,top)]);
        }
    }
    // @brief 양쪽 조각에 같은 접합점을 열거하여 부품 회전 뒤에도 이음 경계를 닫는다.
    let mut joining = BTreeMap::<i64,BTreeSet<i64>>::new();
    for &[(low,bottom),(high,top)] in &bands
    {
        joining.entry(low).or_default().extend(bottom);
        joining.entry(high).or_default().extend(top);
    }
    let mut polygons = Vec::with_capacity(bands.len());
    let mut emitted = 0;
    let mut material = 0i128;
    for [(low,bottom),(high,top)] in bands
    {
        let points = joining[&low].range(bottom[0]..=bottom[1]).map(|&x| [x,low])
            .chain(joining[&high].range(top[0]..=top[1]).rev().map(|&x| [x,high])).collect::<Vec<_>>();
        emitted += points.len();
        if emitted > MAX_VERTICES
        {
            return Err(Error::Resource("KiCad 초기 채움의 분할 꼭짓점 수가 상한을 초과했습니다."));
        }
        material += area(&points);
        polygons.push(points.iter().map(|p| p.map(|value| value as f64/UNITS)).collect());
    }
    Ok((polygons,material as f64/(2.0*UNITS*UNITS)))
}

fn area(points: &[GridPoint]) -> i128
{
    points.iter().zip(points.iter().cycle().skip(1))
        .map(|([ax,ay],[bx,by])| i128::from(*ax)*i128::from(*by)-i128::from(*ay)*i128::from(*bx)).sum()
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 연결 성분을 추가하고 정사각형 안의 원형 구멍이 실제 면적만큼 유지되는지 검사한다.
    #[test]
    fn separates_a_round_bore_and_preserves_disconnected_copper()
    {
        let loops = vec![edges::polygon(&[[0.0,0.0],[8.0,0.0],[8.0,8.0],[0.0,8.0]]),
            vec![edges::arc([4.0,4.0],2.0,0.0,360.0)],
            edges::polygon(&[[9.0,0.0],[11.0,0.0],[11.0,1.0],[9.0,1.0]])];
        let pieces = partition(&loops).unwrap();
        assert!((pieces.material_mm2-66.0+4.0*std::f64::consts::PI).abs() < 0.00015);
        assert!(pieces.polygons.iter().all(|polygon| polygon.iter().all(|&[x,y]| (x-4.0).hypot(y-4.0) >= 2.0-CHORD_MM-QUANTUM_MM)));
    }
}

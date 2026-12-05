//! @brief 네이티브 사각 체적과 도체 다각형 사이의 실제 간극과 통과 셀을 계산한다.

use crate::{Error, Result, project::native_segment_gap};
use geo::{Contains, LineString, Point, Polygon};
use serde_json::{Value, json};

const MAX_PAIRS: usize = 300_000;
const MAX_ROWS: usize = 40;
const CONTACT_MM: f64 = 1e-12;

type Point2 = [f64;2];
type Bounds = [[f64;2];3];

struct Piece
{
    boundary: Vec<Point2>,
    polygon: Polygon<f64>,
    bounds: Bounds,
}

struct Object<'a>
{
    row: &'a Value,
    pieces: Vec<Piece>,
    bounds: Bounds,
}

#[derive(Clone, Copy)]
struct Witness
{
    distance: f64,
    start: [f64;3],
    stop: [f64;3],
}

impl Piece
{
    fn read(raw: &Value) -> Result<Self>
    {
        let (boundary, [lower,upper]) = if raw["kind"] == "box"
        {
            let [[left,right],[bottom,top],z]: Bounds = serde_json::from_value(raw["bounds_mm"].clone())?;
            (vec![[left,bottom],[right,bottom],[right,top],[left,top]], z)
        }
        else
        {
            (serde_json::from_value::<Vec<Point2>>(raw["points_mm"].clone())?,
                serde_json::from_value::<[f64;2]>(raw["z_mm"].clone())?)
        };
        let first = boundary.first().ok_or(Error::Integrity("해석에 사용한 평면 다각형이 비어 있습니다."))?;
        let bounds = boundary.iter().fold([[first[0],first[0]],[first[1],first[1]],[lower,upper]], |mut bounds,&[x,y]| {
            bounds[0] = [bounds[0][0].min(x),bounds[0][1].max(x)];
            bounds[1] = [bounds[1][0].min(y),bounds[1][1].max(y)];
            bounds
        });
        let polygon = Polygon::new(LineString::from(boundary.clone()),Vec::new());
        Ok(Self {boundary,polygon,bounds})
    }

    fn edges(&self) -> impl Iterator<Item = [Point2;2]> + '_
    {
        self.boundary.iter().copied().zip(self.boundary.iter().cycle().skip(1).copied()).map(|(a,b)| [a,b])
    }
}

impl<'a> Object<'a>
{
    fn read(row: &'a Value) -> Result<Self>
    {
        let pieces = row["primitives"].as_array().into_iter().flatten().map(Piece::read).collect::<Result<Vec<_>>>()?;
        let first = pieces.first().ok_or(Error::Integrity("해석 물체의 실제 경계가 없습니다."))?;
        let bounds = pieces.iter().fold(first.bounds, |bounds,piece| std::array::from_fn(|axis| {
            [bounds[axis][0].min(piece.bounds[axis][0]),bounds[axis][1].max(piece.bounds[axis][1])]
        }));
        Ok(Self {row,pieces,bounds})
    }
}

fn box_gap<const N: usize>(a: &[[f64;2];N], b: &[[f64;2];N]) -> f64
{
    a.iter().zip(b).map(|(&[lo_a,hi_a],&[lo_b,hi_b])| (lo_a-hi_b).max(lo_b-hi_a).max(0.0).powi(2)).sum::<f64>().sqrt()
}

fn line_bounds([a,b]: [Point2;2]) -> [[f64;2];2]
{
    std::array::from_fn(|axis| [a[axis].min(b[axis]),a[axis].max(b[axis])])
}

fn projected_gap(a: &Piece, b: &Piece, radius: f64, budget: &mut usize) -> Option<(f64,Point2,Point2)>
{
    for (piece,other) in [(a,b),(b,a)]
    {
        let point = piece.boundary[0];
        if other.polygon.contains(&Point::new(point[0],point[1]))
        {
            return Some((0.0,point,point));
        }
    }
    let mut nearest = None;
    let mut limit = radius;
    for edge_a in a.edges()
    {
        let bounds_a = line_bounds(edge_a);
        let bounds_b = [b.bounds[0],b.bounds[1]];
        if box_gap(&bounds_a,&bounds_b) > limit
        {
            continue;
        }
        for edge_b in b.edges()
        {
            *budget = budget.checked_sub(1)?;
            if box_gap(&bounds_a,&line_bounds(edge_b)) > limit
            {
                continue;
            }
            let (distance,start,stop) = native_segment_gap(edge_a,edge_b);
            if distance <= CONTACT_MM
            {
                return Some((0.0,start,start));
            }
            if distance <= limit && nearest.is_none_or(|previous: (f64,_,_)| distance < previous.0)
            {
                limit = distance;
                nearest = Some((distance,start,stop));
            }
        }
    }
    nearest
}

fn closest_heights(a: [f64;2], b: [f64;2]) -> [f64;2]
{
    if a[1] < b[0]
    {
        return [a[1],b[0]];
    }
    if b[1] < a[0]
    {
        return [a[0],b[1]];
    }
    [a[0].max(b[0]);2]
}

fn nearest(a: &Object<'_>, b: &Object<'_>, radius: f64, budget: &mut usize) -> Option<Witness>
{
    let mut best = None;
    let mut limit = radius;
    for left in &a.pieces
    {
        for right in &b.pieces
        {
            if box_gap(&left.bounds,&right.bounds) > limit
            {
                continue;
            }
            let [za,zb] = closest_heights(left.bounds[2],right.bounds[2]);
            let dz = (za-zb).abs();
            let xy_limit = ((limit-dz)*(limit+dz)).max(0.0).sqrt();
            if let Some((xy,[x1,y1],[x2,y2])) = projected_gap(left,right,xy_limit,budget)
            {
                let distance = xy.hypot(dz);
                if best.is_none_or(|prior: Witness| distance < prior.distance)
                {
                    best = Some(Witness {distance,start:[x1,y1,za],stop:[x2,y2,zb]});
                    limit = distance;
                }
                if distance <= CONTACT_MM
                {
                    return best;
                }
            }
            if *budget == 0
            {
                return None;
            }
        }
    }
    best
}

fn crossed_cells(a: &[f64], b: &[f64], mesh: &[Vec<f64>;3]) -> Vec<Vec<usize>>
{
    let mut events = vec![0.0_f64,1.0];
    for ((&start,&stop),lines) in a.iter().zip(b).zip(mesh)
    {
        if start == stop
        {
            continue;
        }
        let first = lines.partition_point(|&line| line <= start.min(stop));
        let last = lines.partition_point(|&line| line < start.max(stop));
        events.extend(lines[first..last].iter().map(|&line| (line-start)/(stop-start)));
    }
    events.sort_by(f64::total_cmp);
    let mut cells = Vec::new();
    for pair in events.windows(2).filter(|pair| pair[1]-pair[0] > CONTACT_MM)
    {
        let mid = (pair[0]+pair[1])/2.0;
        let indices: Vec<_> = a.iter().zip(b).zip(mesh).map(|((&start,&stop),lines)| {
            let coordinate = start+(stop-start)*mid;
            lines.partition_point(|&line| line <= coordinate).saturating_sub(1).min(lines.len()-2)
        }).collect();
        if cells.last() != Some(&indices)
        {
            cells.push(indices);
        }
    }
    cells
}

/// @brief 기본 격자 두 배 안의 실제 간극을 살피고 예산과 화면 상한을 함께 기록한다.
pub(super) fn report(model: &Value, mesh: &[Vec<f64>;3], grid: f64) -> Result<Value>
{
    let radius = 2.0 * grid;
    let objects = model.as_array().into_iter().flatten().filter(|row| matches!(row["role"].as_str(),Some("dielectric" | "conductor")))
        .map(Object::read).collect::<Result<Vec<_>>>()?;
    let mut candidates = Vec::new();
    for (index,left) in objects.iter().enumerate()
    {
        for right in &objects[index+1..]
        {
            let gap = box_gap(&left.bounds,&right.bounds);
            if gap <= radius
            {
                candidates.push((gap,left,right));
            }
        }
    }
    let id = |object: &Object<'_>| object.row["id"].as_str().unwrap_or_default().to_owned();
    candidates.sort_by(|(ga,la,ra),(gb,lb,rb)| ga.total_cmp(gb).then_with(|| la.bounds[2][0].total_cmp(&lb.bounds[2][0]))
        .then_with(|| id(la).cmp(&id(lb))).then_with(|| id(ra).cmp(&id(rb))));
    let mut budget = MAX_PAIRS;
    let mut evaluated = 0;
    let mut clearances = Vec::new();
    for &(_,left,right) in &candidates
    {
        let witness = nearest(left,right,radius,&mut budget);
        if budget == 0
        {
            break;
        }
        evaluated += 1;
        if let Some(witness) = witness.filter(|witness| witness.distance > CONTACT_MM && witness.distance <= radius)
        {
            clearances.push((witness,left,right));
        }
    }
    clearances.sort_by(|(a,la,ra),(b,lb,rb)| a.distance.total_cmp(&b.distance).then_with(|| a.start[2].total_cmp(&b.start[2]))
        .then_with(|| id(la).cmp(&id(lb))).then_with(|| id(ra).cmp(&id(rb))));
    let rows: Vec<_> = clearances.iter().take(MAX_ROWS).map(|(gap,left,right)| {
        let [start,stop] = [&gap.start,&gap.stop];
        let mut row = json!({"object_ids":[left.row["id"],right.row["id"]],"object_names":[left.row["name"],right.row["name"]],
            "object_roles":[left.row["role"],right.row["role"]],"distance_mm":gap.distance,"z_mm":start[2],
            "points_mm":[start[..2],stop[..2]]});
        if start[2] == stop[2]
        {
            row["cells_xy"] = json!(crossed_cells(&start[..2],&stop[..2],mesh));
        }
        else
        {
            row["other_z_mm"] = json!(stop[2]);
            row["cells_xyz"] = json!(crossed_cells(start,stop,mesh));
        }
        row
    }).collect();
    Ok(json!({"search_radius_mm":radius,"pair_total":candidates.len(),"pair_evaluated":evaluated,
        "clearance_total":clearances.len(),"clearances":rows,"volume_omitted_count":0}))
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn preview_measures_volume_and_sheet_with_actual_crossed_cells() -> Result<()>
    {
        let model = json!([
            {"id":"layer","name":"유전체","role":"dielectric",
             "primitives":[{"kind":"box","bounds_mm":[[0.0,1.0],[0.0,1.0],[0.0,0.5]]}]},
            {"id":"sheet","name":"도체","role":"conductor",
             "primitives":[{"kind":"polygon","points_mm":[[1.25,0.25],[2.0,0.25],[2.0,0.75],[1.25,0.75]],"z_mm":[1.0,1.0]}]},
        ]);
        let mesh = [vec![0.0,1.0,1.125,1.25,2.0],vec![0.0,0.25,1.0],vec![0.0,0.5,0.75,1.0,1.5]];
        let result = report(&model,&mesh,0.5)?;
        assert_eq!(result["clearance_total"],1);
        let row = &result["clearances"][0];
        assert_eq!(row["distance_mm"],json!(0.25_f64.hypot(0.5)));
        assert_eq!(row["points_mm"],json!([[1.0,0.25],[1.25,0.25]]));
        assert_eq!(row["z_mm"],0.5);
        assert_eq!(row["other_z_mm"],1.0);
        assert_eq!(row["cells_xyz"],json!([[1,1,1],[2,1,2]]));
        Ok(())
    }
}

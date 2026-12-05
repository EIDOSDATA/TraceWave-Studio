//! @brief 열린 중심선의 공통 끝에서 모따기와 단일 접선 필렛을 구성한다.

use super::*;
use crate::project::drawing::{curve_boolean::{TOLERANCE_MM,intersections,position},edges::{Edge,Point}};
use centerline::{centerline,closed,distance,identify,open_span,resize,update_point};

struct Joint
{
    center: Point,
    start: f64,
    sweep: f64,
    radius: f64,
}

fn common_end(edges: [Edge;2]) -> Result<[usize;2]>
{
    let mut found = None;
    for left in 0..2
    {
        for right in 0..2
        {
            if distance(position(edges[0],left as f64),position(edges[1],right as f64)) <= TOLERANCE_MM
            {
                if found.replace([left,right]).is_some()
                {
                    return Err(Error::Geometry("두 도체가 만나는 공통 끝점 한 개가 필요합니다.").at_field("selection_ids"));
                }
            }
        }
    }
    found.ok_or_else(|| Error::Geometry("두 도체가 만나는 공통 끝점 한 개가 필요합니다.").at_field("selection_ids"))
}

fn same_width(document: &Value, selected: &[Value]) -> Result<f64>
{
    let first = transform::value(document,&selected[0]["width"],"mm","geometry.width")?;
    let second = transform::value(document,&selected[1]["width"],"mm","geometry.width")?;
    if (first-second).abs() > TOLERANCE_MM
    {
        return Err(Error::Geometry("두 도체의 실제 선폭이 같아야 합니다.").at_field("selection_ids"));
    }
    Ok(first)
}

fn interval(end: usize, t: f64) -> (f64,f64)
{
    if end == 0 {(t,1.0)} else {(0.0,t)}
}

pub(super) fn chamfer(document: &Value, selected: &[Value], values: &Value, origin: Uuid) -> Result<Vec<Value>>
{
    let edges = [centerline(document,&selected[0])?,centerline(document,&selected[1])?];
    if edges.into_iter().any(closed)
    {
        return Err(Error::Geometry("끝점이 구분되는 열린 원호를 선택하십시오.").at_field("selection_ids"));
    }
    same_width(document,selected)?;
    let ends = common_end(edges)?;
    let mut changed = Vec::new();
    let mut contacts = [[0.0;2];2];
    for (index,key) in ["first_setback_mm","second_setback_mm"].into_iter().enumerate()
    {
        let edge = edges[index];
        let span = open_span(edge)?;
        let setback = transform::number(&values[key],key)?;
        if setback <= TOLERANCE_MM || setback >= span-TOLERANCE_MM
        {
            return Err(Error::Geometry("각 절삭 길이는 해당 중심선 길이보다 작아야 합니다.").at_field(key));
        }
        let end = ends[index];
        let t = if end == 0 {setback/span} else {1.0-setback/span};
        let (start,stop) = interval(end,t);
        contacts[index] = position(edge,t);
        changed.push(resize(document,&selected[index],edge,start,stop)?);
    }
    let bridge = Edge::Line {start:contacts[0],end:contacts[1]};
    let length = open_span(bridge)?;
    for (index,row) in changed.iter().enumerate()
    {
        if intersections(bridge,centerline(document,row)?)?.iter().any(|[t,_]| (*t-index as f64).abs()*length > TOLERANCE_MM)
        {
            return Err(Error::Geometry("모따기 선분이 남길 도체와 다시 교차합니다.").at_field("selection_ids"));
        }
    }
    let mut bridge = selected[0].clone();
    for key in ["center","radius","start_angle","sweep_angle"]
    {
        bridge.as_object_mut().expect("원래 중심선 객체").remove(key);
    }
    bridge["kind"] = json!("line_path");
    bridge["start"] = quantities(contacts[0]);
    bridge["end"] = quantities(contacts[1]);
    identify(document,&mut bridge,origin,"chamfer")?;
    changed.push(bridge);
    Ok(changed)
}

pub(super) fn fillet(document: &Value, selected: &[Value], values: &Value, operation: &str, origin: Uuid) -> Result<Vec<Value>>
{
    let radius = transform::number(&values["radius_mm"],"radius_mm")?;
    if radius <= 0.0 || radius > transform::MAX_MM
    {
        return Err(Error::Geometry("필렛 반경은 0보다 크고 1000000 mm 이하여야 합니다.").at_field("radius_mm"));
    }
    let width = same_width(document,selected)?;
    let edges = [centerline(document,&selected[0])?,centerline(document,&selected[1])?];
    let ends = common_end(edges)?;
    let mut result = if operation == "line_fillet"
    {
        line_fillet(document,selected,edges,ends,radius)?
    }
    else
    {
        if radius <= width/2.0
        {
            return Err(Error::Geometry("원호 필렛 반경은 도체 선폭의 절반보다 커야 합니다.").at_field("radius_mm"));
        }
        curved_fillet(document,selected,edges,ends,radius)?
    };
    result.0.push(fillet_object(document,&selected[0],origin,result.1)?);
    Ok(result.0)
}

fn source_angle(point: Point) -> f64
{
    point[1].atan2(point[0])*(180.0/std::f64::consts::PI)
}

fn length([x,y]: Point) -> f64
{
    x.hypot(y)
}

fn add(a: Point, b: Point) -> Point
{
    [a[0]+b[0],a[1]+b[1]]
}

fn delta(a: Point, b: Point) -> Point
{
    [a[0]-b[0],a[1]-b[1]]
}

fn cross(a: Point, b: Point) -> f64
{
    a[0]*b[1]-a[1]*b[0]
}

fn scale(point: Point, factor: f64) -> Point
{
    point.map(|value| value*factor)
}

fn line_fillet(document: &Value, selected: &[Value], edges: [Edge;2], ends: [usize;2], radius: f64) -> Result<(Vec<Value>,Joint)>
{
    let vertices = [position(edges[0],ends[0] as f64),position(edges[1],ends[1] as f64)];
    let directions = [delta(position(edges[0],(1-ends[0]) as f64),vertices[0]),delta(position(edges[1],(1-ends[1]) as f64),vertices[1])];
    let lengths = directions.map(length);
    let shortest = lengths[0].min(lengths[1]);
    if shortest <= TOLERANCE_MM
    {
        return Err(Error::Geometry("공통 끝점 밖에 길이가 있는 직선이 필요합니다.").at_field("selection_ids"));
    }
    let [first,second] = [directions[0].map(|value| value/lengths[0]),directions[1].map(|value| value/lengths[1])];
    let normal = cross(first,second);
    if normal.abs() <= 1e-9
    {
        return Err(Error::Geometry("같은 직선이나 거의 평행한 직선에는 필렛을 만들 수 없습니다.").at_field("selection_ids"));
    }
    let half = normal.abs().atan2(first[0]*second[0]+first[1]*second[1])/2.0;
    let offset = radius/half.tan();
    if offset <= TOLERANCE_MM || offset >= shortest-TOLERANCE_MM
    {
        return Err(Error::Geometry("이 반경은 직선 범위 안에 두 접점을 만들지 못합니다.").at_field("radius_mm"));
    }
    let vertex = add(vertices[0],vertices[1]).map(|number| number/2.0);
    let bisector = add(first,second);
    let center = add(vertex,scale(bisector,radius/(half.sin()*length(bisector))));
    if !center.iter().all(|value| value.abs() <= transform::MAX_MM)
    {
        return Err(Error::Resource("필렛 중심이 좌표 범위를 벗어났습니다.").at_field("radius_mm"));
    }
    let contacts = [add(vertex,scale(first,offset)),add(vertex,scale(second,offset))];
    let angles = contacts.map(|point| source_angle(delta(point,center)));
    let change = angles[1]-angles[0];
    let sweep = change-(change/360.0).round_ties_even()*360.0;
    let mut rows = selected.to_vec();
    for index in 0..2
    {
        let field = ["start","end"][ends[index]];
        update_point(document,&mut rows[index][field],contacts[index],"geometry.endpoint")?;
    }
    Ok((rows,Joint {center,start:angles[0],sweep,radius}))
}

struct Candidate
{
    length: f64,
    positions: [f64;2],
    joint: Joint,
}

fn curved_fillet(document: &Value, selected: &[Value], edges: [Edge;2], ends: [usize;2], radius: f64) -> Result<(Vec<Value>,Joint)>
{
    let spans = [open_span(edges[0])?,open_span(edges[1])?];
    if edges.iter().any(|edge| closed(*edge) || matches!(edge,Edge::Arc {radius:original,..} if original-radius <= TOLERANCE_MM))
    {
        return Err(Error::Geometry("원래 원호보다 작은 필렛 반경과 열린 원호를 지정하십시오.").at_field("radius_mm"));
    }
    let mut candidates = Vec::<Candidate>::new();
    for first in offsets(edges[0],spans[0],radius)
    {
        for second in offsets(edges[1],spans[1],radius)
        {
            let hits = match intersections(first,second)
            {
                Ok(value) => value,
                Err(Error::Unsupported(_)) => continue,
                Err(error) => return Err(error),
            };
            for parameters in hits
            {
                if let Some(candidate) = tangent_candidate(edges,ends,spans,[first,second],parameters,radius)
                    && candidates.iter().all(|other| distance(other.joint.center,candidate.joint.center) > TOLERANCE_MM)
                {
                    candidates.push(candidate);
                }
            }
        }
    }
    candidates.sort_by(|left,right| left.length.total_cmp(&right.length));
    if candidates.len() >= 2 && (candidates[1].length-candidates[0].length).abs() <= TOLERANCE_MM
    {
        return Err(Error::Geometry("이 반경으로 유일한 접선 필렛을 찾을 수 없습니다.").at_field("radius_mm"));
    }
    let best = candidates.into_iter().next()
        .ok_or_else(|| Error::Geometry("이 반경으로 유일한 접선 필렛을 찾을 수 없습니다.").at_field("radius_mm"))?;
    let mut result = Vec::new();
    for index in 0..2
    {
        let (start,stop) = interval(ends[index],best.positions[index]);
        result.push(resize(document,&selected[index],edges[index],start,stop)?);
    }
    Ok((result,best.joint))
}

fn tangent(edge: Edge, t: f64, span: f64) -> Point
{
    match edge
    {
        Edge::Line {start,end} => delta(end,start).map(|value| value/span),
        Edge::Arc {center,radius,sweep,..} =>
        {
            let [x,y] = delta(position(edge,t),center);
            let sign = sweep.signum();
            [-sign*y/radius,sign*x/radius]
        }
    }
}

fn offsets(edge: Edge, span: f64, radius: f64) -> [Edge;2]
{
    [-1.0,1.0].map(|sign| match edge
    {
        Edge::Line {start,end} =>
        {
            let [x,y] = tangent(edge,0.0,span);
            let move_point = |point| add(point,[-sign*radius*y,sign*radius*x]);
            Edge::Line {start:move_point(start),end:move_point(end)}
        }
        Edge::Arc {center,radius:original,start,sweep} => Edge::Arc {center,radius:original+sign*radius,start,sweep},
    })
}

fn tangent_candidate(edges: [Edge;2], ends: [usize;2], spans: [f64;2], offsets: [Edge;2], positions: [f64;2], radius: f64) -> Option<Candidate>
{
    let lengths = [0,1].map(|i| (positions[i]-ends[i] as f64).abs()*spans[i]);
    if (0..2).any(|index| lengths[index] <= TOLERANCE_MM || lengths[index] >= spans[index]-TOLERANCE_MM)
    {
        return None;
    }
    let center = add(position(offsets[0],positions[0]),position(offsets[1],positions[1])).map(|value| value/2.0);
    let radial = [0,1].map(|i| delta(position(edges[i],positions[i]),center));
    if center.iter().any(|value| value.abs() > transform::MAX_MM)
        || radial.iter().any(|point| (length(*point)-radius).abs() > TOLERANCE_MM.max(radius*1e-10))
    {
        return None;
    }
    let arrival = scale(tangent(edges[0],positions[0],spans[0]),if ends[0] == 1 {1.0} else {-1.0});
    let departure = scale(tangent(edges[1],positions[1],spans[1]),if ends[1] == 1 {-1.0} else {1.0});
    let first_cross = cross(radial[0],arrival);
    let sign = if first_cross > 0.0 {1.0} else {-1.0};
    if first_cross*sign < radius*(1.0-1e-9) || cross(radial[1],departure)*sign < radius*(1.0-1e-9)
    {
        return None;
    }
    let start = source_angle(radial[0]);
    let sweep = ((source_angle(radial[1])-start)*sign).rem_euclid(360.0);
    if sweep <= 1e-8 || sweep >= 180.0
    {
        return None;
    }
    Some(Candidate {length:lengths[0]+lengths[1],positions,joint:Joint {center,start,sweep:sign*sweep,radius}})
}

fn fillet_object(document: &Value, source: &Value, origin: Uuid, joint: Joint) -> Result<Value>
{
    let mut row = source.clone();
    for key in ["start","end"]
    {
        row.as_object_mut().expect("검토한 중심선 객체").remove(key);
    }
    row["kind"] = json!("arc_path");
    row["center"] = quantities(joint.center);
    row["radius"] = quantity(joint.radius,"length","mm");
    row["start_angle"] = quantity(joint.start,"angle","deg");
    row["sweep_angle"] = quantity(joint.sweep,"angle","deg");
    identify(document,&mut row,origin,"fillet")?;
    Ok(row)
}

fn quantity(value: f64, dimension: &str, unit: &str) -> Value
{
    let scale = crate::project::network_import::quantity::unit_scale(unit,dimension)
        .expect("새 중심선의 원래 단위를 확인했습니다.");
    json!({"value_si":value*scale,"dimension":dimension,"display_unit":unit,"status":"user_entered","source_refs":[]})
}

fn quantities(point: Point) -> Value
{
    json!(point.map(|number| quantity(number,"length","mm")))
}

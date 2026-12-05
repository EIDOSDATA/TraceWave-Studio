//! @brief 구동 거리를 바꿀 때 기판 범위, 가공 구멍과 실제 급전 접촉을 검사한다.

use super::{difference,holes,points};
use crate::project::{
    canvas_scene,
    constraints::{TOLERANCE,find,number,point,rows,sketch_model::Model},
    drawing::{edges::{self,Edge},pcb_board},
    pcb_features,
};
use crate::{Error,Result};
use geo::{BoundingRect,Coord,Distance,Euclidean,Line,LineString,Point,Polygon,Relate,Validation};
use serde_json::{Value,json};
use std::collections::{BTreeSet,VecDeque};
use std::f64::consts::FRAC_PI_8;

const CURVE_MM: f64 = 0.005;
const SHEET_MM: f64 = 1e-8;
const CONTACT_MM: f64 = 1e-7;
const MAX_POLYGON_POINTS: usize = 8192;

fn axis(port: &Value, delta: [f64;3]) -> Option<usize>
{
    let direction: [f64;3] = std::array::from_fn(|index| port["direction"][index].as_f64().unwrap_or(f64::NAN));
    (0..2).find(|&axis| direction[axis].abs() == 1.0 && delta[axis]*direction[axis] > TOLERANCE &&
        (0..3).filter(|&index| index != axis).all(|index| direction[index] == 0.0 && delta[index].abs() <= TOLERANCE))
}

fn bound(point: &Value) -> bool
{
    rows(point).iter().any(|axis| axis.get("parameter_id").is_some())
}

pub(super) fn drive_reason(document: &Value, anchors: &Value, points: [[f64;3];2]) -> &'static str
{
    let ids = &anchors["ids"];
    let owners = pcb_features::owner_map(document);
    if anchors["kind"] == "holes"
    {
        if let Some(row) = holes(document).find(|row| row["id"] == ids[1]) &&
            row["shape"]["kind"] == "circle" && row["plating"]["state"] == "unplated" &&
            rows(&row["surface_cut_ids"]).is_empty() && !owners.contains_key(&("pcb.holes",ids[1].as_str().unwrap_or_default()))
        {
            if bound(&row["shape"]["center"])
            {
                return "두 번째 홀 중심이 매개변수에 연결되어 있습니다.";
            }
            return "";
        }
        return "두 번째 기준점은 풋프린트나 표면에 연결되지 않은 비도금 원형 홀이 필요합니다.";
    }
    let port = find(document,"ports",&ids[0]).unwrap_or(&Value::Null);
    let Some(axis) = axis(port,difference(points))
    else
    {
        return "구동 급전은 X 또는 Y축과 나란한 양단에 적용합니다.";
    };
    let moving = find(document,"geometry",&port["positive_geometry_id"]);
    let fixed = find(document,"geometry",&port["reference_geometry_id"]);
    let (Some(moving),Some(fixed)) = (moving,fixed)
    else
    {
        return "같은 기판 층에서 신호 단자가 선 또는 패드인 급전을 선택하세요.";
    };
    if document["board"].is_null() || !matches!(moving["kind"].as_str(),Some("line_path" | "pad"))
        || moving["layer_id"] != fixed["layer_id"] || [moving,fixed].iter().any(|row| row["frame_id"] != document["board"]["frame_id"])
    {
        return "같은 기판 층에서 신호 단자가 선 또는 패드인 급전을 선택하세요.";
    }
    let id = &moving["id"];
    if owners.contains_key(&("geometry",id.as_str().unwrap_or_default()))
        || rows(&document["geometry"]).iter().any(|row| row["kind"] == "via")
        || rows(&document["ports"]).iter().filter(|row| row["id"] != port["id"]).any(|row|
            row["reference_geometry_id"] == *id || row["positive_geometry_id"] == *id)
        || port["excitation_box"]["stop"][axis].get("parameter_id").is_some()
    {
        return "비아, 다른 급전, 풋프린트 또는 매개변수와 결합된 입력에서는 참조 치수를 사용하세요.";
    }
    if ["start","end","center"].iter().any(|key| bound(&moving[*key]))
    {
        return "신호 단자의 이동 좌표가 매개변수에 연결되어 있습니다.";
    }
    ""
}

fn line([a,b]: [[f64;2];2]) -> Line
{
    Line::new(Coord {x:a[0],y:a[1]},Coord {x:b[0],y:b[1]})
}

fn xy([x,y,_]: [f64;3]) -> [f64;2]
{
    [x,y]
}

/// @brief 도면과 공통인 해석 경계에 공개 접촉 비교의 분할 허용값을 적용한다.
fn polygon(boundaries: &[Vec<Edge>]) -> Result<Polygon>
{
    let mut rings = Vec::new();
    let mut total = 0;
    for boundary in boundaries
    {
        let mut points = Vec::new();
        for edge in boundary
        {
            match *edge
            {
                Edge::Line {start:[x,y],..} => points.push(Coord {x,y}),
                Edge::Arc {center,radius,start,sweep} =>
                {
                    let angle = 2.0*(1.0-CURVE_MM/radius).clamp(-1.0,1.0).acos();
                    let count = (sweep.abs().to_radians()/angle.min(FRAC_PI_8)).ceil().max(1.0);
                    if !count.is_finite() || count > MAX_POLYGON_POINTS as f64
                    {
                        return Err(Error::Resource("곡선의 native polygon 분할 수가 상한을 넘습니다.").at_field("geometry"));
                    }
                    let mut count = count as usize;
                    if (sweep.abs()-180.0).abs() <= 1e-10 && count % 2 == 1
                    {
                        count += 1;
                    }
                    for index in 0..count
                    {
                        let [x,y] = edges::polar(center,radius,start+sweep*index as f64/count as f64);
                        points.push(Coord {x,y});
                    }
                }
            }
            if total+points.len() > MAX_POLYGON_POINTS
            {
                return Err(Error::Resource("접촉 검사의 전체 polygon 점 상한 8192개를 초과했습니다.").at_field("geometry"));
            }
        }
        total += points.len();
        rings.push(LineString::new(points));
    }
    let Some(outer) = rings.first()
    else
    {
        return Err(Error::Geometry("도체의 native polygon이 없습니다.").at_field("geometry"));
    };
    let polygon = Polygon::new(outer.clone(),rings.split_off(1));
    if !polygon.is_valid()
    {
        return Err(Error::Geometry("해석 polygon의 경계가 퇴화했습니다.").at_field("geometry"));
    }
    Ok(polygon)
}

fn conductor(document: &Value, row: &Value) -> Result<Polygon>
{
    if document["board"].is_null() || row["frame_id"] != document["board"]["frame_id"]
    {
        return Err(Error::Conflict("접촉을 검토할 같은 기판 좌표계의 유한 도체 형상이 필요합니다.").at_field("anchors"));
    }
    let projected = canvas_scene::projected_shape(document,row)?;
    if row["kind"] == "via"
    {
        let center = edges::point(&projected["center"])?;
        let radius = edges::positive(&projected["finished_hole_diameter"])?/2.0+
            edges::positive(&projected["plating_thickness"])?;
        return polygon(&[vec![edges::arc(center,radius,0.0,360.0)]]);
    }
    polygon(&edges::shape(&projected)?)
}

fn voids(document: &Value, excluded: Option<&Value>) -> Result<Vec<Polygon>>
{
    rows(&document["pcb"]["holes"]).iter().chain(rows(&document["board"]["cutouts"]))
        .filter(|row| Some(&row["id"]) != excluded).map(|row| {
            if document["board"].is_null() || row["frame_id"] != document["board"]["frame_id"]
            {
                return Err(Error::Conflict("홀 또는 절삭의 기판 좌표계를 확인하세요.").at_field("anchors"));
            }
            let shape = pcb_board::profile_shape(document,&row["shape"])?;
            polygon(&pcb_board::boundary(&shape,0.0)?)
        }).collect()
}

enum Bounds
{
    Round {centers:Vec<[f64;2]>, radius:f64},
    Contour,
}

/// @brief 사각 및 원형 기판은 원형 끝단의 해석 극점을 사용하고 다각 기판은 가공 여유를 검사한다.
fn inside_board(document: &Value, part: &Polygon, bounds: Bounds) -> Result<bool>
{
    let board = canvas_scene::displayed_board(document,&mut Vec::new());
    let (bounds_board,outline) = edges::outline(&board)?;
    if board["kind"] == "polygon"
    {
        let boundary = polygon(&[outline])?;
        return Ok(boundary.relate(part).is_contains() && Euclidean.distance(boundary.exterior(),part) > CURVE_MM);
    }
    if board["kind"] == "circle"
    {
        let [x,y] = edges::point(&board["center"])?;
        let radius = edges::positive(&board["radius"])?;
        return Ok(match bounds
        {
            Bounds::Round {centers,radius:body} => centers.iter().all(|[a,b]| (x-a).hypot(y-b)+body <= radius+1e-9),
            Bounds::Contour => part.exterior().0.iter().all(|point| (x-point.x).hypot(y-point.y) <= radius+1e-9),
        });
    }
    let [left,bottom,right,top] = bounds_board;
    Ok(match bounds
    {
        Bounds::Round {centers,radius} => centers.iter().all(|[x,y]|
            x-radius >= left-1e-9 && x+radius <= right+1e-9 && y-radius >= bottom-1e-9 && y+radius <= top+1e-9),
        Bounds::Contour => part.bounding_rect().is_some_and(|bounds| bounds.min().x >= left-1e-9
            && bounds.max().x <= right+1e-9 && bounds.min().y >= bottom-1e-9 && bounds.max().y <= top+1e-9),
    })
}

fn update(original: &Value, quantity: &mut Value, next: f64) -> Result<()>
{
    if number(original,quantity,"length")? == next
    {
        return Ok(());
    }
    if quantity.get("parameter_id").is_some()
    {
        return Err(Error::Conflict("매개변수에 연결된 치수입니다. 해당 매개변수를 편집하십시오.").at_field("target_mm"));
    }
    if !next.is_finite() || next.abs() > 1e6
    {
        return Err(Error::Resource("정밀 편집의 좌표/치수 상한을 초과했습니다.").at_field("target_mm"));
    }
    let next_si = next*0.001+0.0;
    if quantity["value_si"].as_f64() != Some(next_si)
    {
        quantity["value_si"] = json!(next_si);
        quantity["status"] = json!("user_entered");
    }
    Ok(())
}

fn replace_point<const N:usize>(document: &Value, quantity: &mut Value, position: [f64;N]) -> Result<()>
{
    for (index,value) in position.into_iter().enumerate()
    {
        update(document,&mut quantity[index],value)?;
    }
    Ok(())
}

fn find_mut<'a>(array: &'a mut Value, id: &Value) -> Result<&'a mut Value>
{
    array.as_array_mut().and_then(|rows| rows.iter_mut().find(|row| row["id"] == *id))
        .ok_or(Error::Conflict("검토한 스마트 치수의 기준 객체를 찾지 못했습니다.").at_field("anchors"))
}

fn move_hole(document: &Value, candidate: &mut Value, id: &Value, destination: [f64;2]) -> Result<()>
{
    let row = find_mut(&mut candidate["pcb"]["holes"],id)?;
    replace_point(document,&mut row["shape"]["center"],destination)?;
    let changed = row.clone();
    let shape = pcb_board::profile_shape(candidate,&changed["shape"])?;
    let moved = polygon(&pcb_board::boundary(&shape,0.0)?)?;
    let radius = number(candidate,&changed["shape"]["diameter"],"length")?/2.0;
    if !inside_board(candidate,&moved,Bounds::Round {centers:vec![destination],radius})?
    {
        return Err(Error::Conflict("이동한 홀의 외곽이 기판을 벗어납니다.").at_field("target_mm"));
    }
    let mut obstacles = voids(candidate,Some(id))?;
    for row in rows(&candidate["geometry"])
    {
        obstacles.push(conductor(candidate,row)?);
    }
    if obstacles.iter().any(|other| Euclidean.distance(&moved,other) <= CURVE_MM)
    {
        return Err(Error::Conflict("이동한 홀이 다른 홀, 절삭 또는 도체와 겹치거나 닿습니다.").at_field("target_mm"));
    }
    Ok(())
}

fn boundary_gap(polygon: &Polygon, [x,y]: [f64;2]) -> f64
{
    std::iter::once(polygon.exterior()).chain(polygon.interiors()).map(|ring| Euclidean.distance(ring,&Point::new(x,y)))
        .fold(f64::INFINITY,f64::min)
}

struct Contacts
{
    signal: Polygon,
    neighbors: BTreeSet<String>,
}

/// @brief 급전 양단, 열린 간극 및 다른 전기 의미와의 실제 접촉을 검사한다.
fn contacts(document: &Value, port: &Value, layer_id: &Value, ends: [[f64;3];2]) -> Result<Contacts>
{
    let layer = find(document,"stackup",layer_id).filter(|row| row["role"] == "conductor")
        .ok_or(Error::Conflict("급전 양단의 도체 층을 확인하세요.").at_field("anchors"))?;
    let surface = Model::new(document).contact_surface(layer_id)?;
    if ends[0][2] != ends[1][2]
    {
        return Err(Error::Port("평면 급전 양끝의 sheet 높이가 다릅니다.").at_field("anchors"));
    }
    if (ends[0][2]-surface).abs() > SHEET_MM
    {
        return Err(Error::Port("급전 양끝의 native 도체 높이 또는 식별이 다릅니다.").at_field("anchors"));
    }
    let mut bodies = Vec::new();
    let mut count = 0;
    for row in rows(&document["geometry"]).iter().filter(|row| row["layer_id"] == *layer_id)
    {
        let body = conductor(document,row)?;
        count += body.exterior().0.len().saturating_sub(1)+body.interiors().iter().map(|ring| ring.0.len().saturating_sub(1)).sum::<usize>();
        if count > MAX_POLYGON_POINTS || bodies.len() == 64
        {
            return Err(Error::Resource("도체 접촉 검사의 형상 또는 꼭짓점 상한을 초과했습니다.").at_field("geometry"));
        }
        bodies.push((row,body));
    }
    let find_body = |id: &Value| bodies.iter().position(|(row,_)| row["id"] == *id)
        .ok_or(Error::Port("급전 양끝의 native 도체 높이 또는 식별이 다릅니다.").at_field("anchors"));
    let reference = find_body(&port["reference_geometry_id"])?;
    let signal = find_body(&port["positive_geometry_id"])?;
    for (index,end) in [reference,signal].into_iter().zip(ends)
    {
        if boundary_gap(&bodies[index].1,xy(end)) > CONTACT_MM
        {
            return Err(Error::Port("급전 양끝이 실제 native polygon 경계에 닿지 않습니다. 곡선 근사 접촉점을 보존하거나 급전 위치를 수정하십시오.").at_field("anchors"));
        }
    }
    let [dx,dy,_] = difference(ends);
    let gap = dx.hypot(dy);
    if gap <= 8.0*CONTACT_MM
    {
        return Err(Error::Port("급전 간극이 접촉 판정 정밀도보다 작습니다.").at_field("target_mm"));
    }
    let [a,b] = ends.map(xy);
    let shift = [dx*4.0*CONTACT_MM/gap,dy*4.0*CONTACT_MM/gap];
    let open_gap = line([[a[0]+shift[0],a[1]+shift[1]],[b[0]-shift[0],b[1]-shift[1]]]);
    if bodies.iter().any(|(_,body)| Euclidean.distance(&open_gap,body) <= CONTACT_MM)
    {
        return Err(Error::Port("열린 급전 간극이 native 도체 polygon과 교차하거나 접합니다.").at_field("target_mm"));
    }
    let material = |row: &Value| {
        if row["material_ref"].is_null()
        {
            layer["material_id"].clone()
        }
        else
        {
            row["material_ref"].clone()
        }
    };
    let mut links = vec![Vec::new();bodies.len()];
    for (i,(a,left)) in bodies.iter().enumerate()
    {
        for (j,(b,right)) in bodies.iter().enumerate().skip(i+1)
        {
            let compatible = !a["net_id"].is_null() && a["net_id"] == b["net_id"] && material(a) == material(b);
            let distance = Euclidean.distance(left,right);
            if compatible && distance <= CONTACT_MM
            {
                links[i].push(j);
                links[j].push(i);
            }
            if !compatible && distance <= 2.0*CURVE_MM+CONTACT_MM
            {
                return Err(Error::Connectivity("서로 다른 net 또는 sheet 재료의 도체가 접촉하거나 곡선 근사 오차 이내로 가깝습니다.").at_field("geometry"));
            }
        }
    }
    for (index,_) in bodies.iter().enumerate().filter(|(_,entry)| entry.0["role"] == "short")
    {
        let mut queue = VecDeque::from([index]);
        let mut component = BTreeSet::new();
        while let Some(next) = queue.pop_front()
        {
            if component.insert(next)
            {
                queue.extend(&links[next]);
            }
        }
        if !component.contains(&reference) || !component.contains(&signal) ||
            !["ground","radiator"].iter().all(|role| component.iter().any(|i| bodies[*i].0["role"] == *role))
        {
            return Err(Error::Connectivity("명시적 short는 ground/radiator와 포트 양단의 같은 전기 연결 성분에 속해야 합니다.").at_field("geometry"));
        }
    }
    let neighbors = links[signal].iter().filter_map(|&index| bodies[index].0["id"].as_str().map(str::to_owned)).collect();
    Ok(Contacts {signal:bodies[signal].1.clone(),neighbors})
}

fn move_feed(document: &Value, candidate: &mut Value, anchors: &Value, old: [[f64;3];2], destination: [f64;3]) -> Result<()>
{
    let identity = &anchors["ids"][0];
    let port = find(document,"ports",identity).ok_or(Error::Conflict("급전 원본을 찾지 못했습니다.").at_field("anchors"))?;
    let id = &port["positive_geometry_id"];
    let original = find(document,"geometry",id).ok_or(Error::Conflict("신호 단자의 원본을 찾지 못했습니다.").at_field("anchors"))?;
    let layer = &original["layer_id"];
    let prior = contacts(document,port,layer,old)?;
    let signal_is_line = original["kind"] == "line_path";
    let field = if signal_is_line
    {
        let radius = number(document,&original["width"],"length")?/2.0;
        let [x,y] = xy(old[1]);
        let cap = [x+radius*port["direction"][0].as_f64().unwrap_or_default(),
            y+radius*port["direction"][1].as_f64().unwrap_or_default()];
        let mut matches = Vec::new();
        for key in ["start","end"]
        {
            let [x,y] = point(document,&original[key])?;
            if (x-cap[0]).hypot(y-cap[1]) <= TOLERANCE
            {
                matches.push(key);
            }
        }
        let [field] = matches.as_slice()
        else
        {
            return Err(Error::Conflict("신호 단자 길이는 급전과 맞닿는 선의 끝에서만 구동할 수 있습니다.").at_field("anchors"));
        };
        *field
    }
    else
    {
        "center"
    };
    let [x,y] = point(document,&original[field])?;
    let moving = find_mut(&mut candidate["geometry"],id)?;
    replace_point(document,&mut moving[field],[x+(destination[0]-old[1][0]),y+(destination[1]-old[1][1])])?;
    let moving = moving.clone();
    let next_port = find_mut(&mut candidate["ports"],identity)?;
    replace_point(document,&mut next_port["excitation_box"]["stop"],destination)?;
    let next_port = next_port.clone();
    let bounds = if signal_is_line
    {
        let start = point(candidate,&moving["start"])?;
        let end = point(candidate,&moving["end"])?;
        if (start[0]-end[0]).hypot(start[1]-end[1]) <= TOLERANCE
        {
            return Err(Error::Conflict("선의 구동 끝과 고정 끝이 겹칩니다.").at_field("target_mm"));
        }
        Bounds::Round {centers:vec![start,end],radius:number(candidate,&moving["width"],"length")?/2.0}
    }
    else if moving["pad_shape"] == "circle"
    {
        Bounds::Round {centers:vec![point(candidate,&moving["center"])?],radius:number(candidate,&moving["size"][0],"length")?/2.0}
    }
    else
    {
        Bounds::Contour
    };
    let updated = points(candidate,anchors)?;
    let later = contacts(candidate,&next_port,layer,updated)?;
    if !inside_board(candidate,&later.signal,bounds)?
    {
        return Err(Error::Conflict("이동한 신호 단자가 기판을 벗어납니다.").at_field("target_mm"));
    }
    if prior.neighbors != later.neighbors
    {
        return Err(Error::Conflict("새 급전 길이가 신호 단자의 기존 도체 접촉을 바꿉니다.").at_field("target_mm"));
    }
    let gap = line(updated.map(xy));
    if voids(candidate,None)?.iter().any(|obstacle| Euclidean.distance(&later.signal,obstacle) <= CURVE_MM
        || Euclidean.distance(&gap,obstacle) <= CONTACT_MM)
    {
        return Err(Error::Conflict("이동한 급전 또는 신호 단자가 홀이나 절삭과 겹칩니다.").at_field("target_mm"));
    }
    Ok(())
}

/// @brief 현재 방향에서 거리만 바꾼 뒤 실제 가공 및 접촉 경계를 다시 대조한다.
pub(super) fn drive(document: &Value, anchors: &Value, target: f64) -> Result<Value>
{
    let old = points(document,anchors)?;
    let reason = drive_reason(document,anchors,old);
    if !reason.is_empty()
    {
        return Err(Error::Conflict(reason).at_field("anchors"));
    }
    let [x,y,z] = difference(old);
    let length = x.hypot(y).hypot(z);
    if length <= TOLERANCE
    {
        return Err(Error::Conflict("같은 위치에 있는 기준점에서 구동 방향을 정할 수 없습니다.").at_field("anchors"));
    }
    let destination = if (target-length).abs() <= TOLERANCE
    {
        old[1]
    }
    else
    {
        let delta = [x,y,z];
        std::array::from_fn(|index| old[0][index]+delta[index]*target/length)
    };
    let mut candidate = document.clone();
    if anchors["kind"] == "holes"
    {
        move_hole(document,&mut candidate,&anchors["ids"][1],xy(destination))?;
    }
    else
    {
        move_feed(document,&mut candidate,anchors,old,destination)?;
    }
    Ok(candidate)
}

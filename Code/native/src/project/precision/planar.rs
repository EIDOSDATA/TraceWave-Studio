//! @brief 같은 평면의 다각형 집합과 직선 모서리 오프셋을 계산한다.

use super::{transform,*};
use geo::{Area,BooleanOps,Coord,Distance,Euclidean,Line,LineString,MultiPolygon,Point,Polygon,Relate,Validation};
use geo::algorithm::bool_ops::unary_union;
use geo::algorithm::buffer::Buffer;
use geo::line_intersection::{LineIntersection,line_intersection};
use std::cmp::Ordering;

const BOUNDARY_EPSILON_MM: f64 = 1e-8;

pub(super) fn is_operation(operation: &str) -> bool
{
    matches!(operation,"union" | "difference" | "intersection" | "offset")
}

pub(super) fn backend() -> Value
{
    json!({"name":"geo","version":"0.34.0","available":true,"reason":""})
}

pub(super) fn reason(document: &Value, selected: &[Value], operation: &str) -> &'static str
{
    if selected.iter().any(|row| row["kind"] != "planar_region")
    {
        return "현재 평면 연산은 직선 외곽과 구멍을 가진 도체 영역만 지원합니다.";
    }
    if operation != "offset" && selected.len() < 2
    {
        return "집합 연산에는 두 개 이상 영역이 필요합니다.";
    }
    let first = &selected[0];
    let fields = ["frame_id","layer_id","net_id","material_ref","role","include_in_em","include_in_export"];
    if selected[1..].iter().any(|row| fields.iter().any(|key| row[*key] != first[*key]))
    {
        return "좌표계/층/net/재료/역할/해석 및 출력 포함 상태가 같은 영역만 연산할 수 있습니다.";
    }
    for row in selected
    {
        if rings(row).flat_map(rows).flat_map(rows).any(|quantity|
            quantity.get("parameter_id").is_some() || quantity["value_si"].is_null())
        {
            return "좌표가 미정이거나 매개변수에 결합되어 있습니다. 자동으로 리터럴 영역으로 변환하지 않습니다.";
        }
        if super::copper::review_values(document,row).is_some()
        {
            return "원래 경계를 복원한 뒤 자동 채움 영역을 편집하십시오.";
        }
        let message = super::referenced(document,&row["id"]);
        if !message.is_empty()
        {
            return message;
        }
    }
    ""
}

/// @brief 실제 결과 영역에 새 ID를 배정하되 원래 객체와 좌표 출처를 보존한다.
pub(super) fn candidate(document: &Value, selected: &[Value], operation: &str, values: &Value, origin: Uuid) -> Result<Vec<Value>>
{
    let shapes = selected.iter().map(|row| polygon(document,row)).collect::<Result<Vec<_>>>()?;
    let output = if operation == "offset"
    {
        offset(&shapes[0],values)?
    }
    else
    {
        boolean(&shapes,operation)?
    };
    if output.0.is_empty()
    {
        return Err(Error::Geometry("결과 면적이 없습니다.").at_field("operation"));
    }
    if output.0.len() > MAX_SELECTION
    {
        return Err(Error::Resource("평면 연산 결과가 최대 16개 영역을 초과했습니다.").at_field("operation"));
    }
    let mut sorted = output.0.iter().map(Region::read).collect::<Result<Vec<_>>>()?;
    sorted.sort_by(Region::compare);
    let sources = sources(selected)?;
    let mut result = Vec::with_capacity(sorted.len());
    let existing = super::super::canvas_scene::labels(rows(&document["geometry"]))?;
    let mut names = existing.into_values().collect::<Vec<_>>();
    for (index,region) in sorted.into_iter().enumerate()
    {
        let mut row = selected[0].clone();
        row["id"] = json!(Uuid::new_v5(&origin,format!("geometry:{index}").as_bytes()));
        let name = super::super::canvas_scene::numbered_name(super::super::canvas_scene::shape_name_prefix(&row),names.iter().map(String::as_str));
        row["name"] = json!(name);
        names.push(name);
        row["outer"] = region.quantities(&region.outer,&sources);
        row["holes"] = json!(region.holes.iter().map(|ring| region.quantities(ring,&sources)).collect::<Vec<_>>());
        result.push(row);
    }
    Ok(result)
}

fn rings(row: &Value) -> impl Iterator<Item=&Value>
{
    std::iter::once(&row["outer"]).chain(rows(&row["holes"]))
}

fn polygon(document: &Value, row: &Value) -> Result<Polygon>
{
    let mut rings = rings(row).map(|ring| {
        rows(ring).iter().map(|point| transform::point(document,point).map(|[x,y]| Coord {x,y}))
            .collect::<Result<Vec<_>>>().map(LineString::new)
    });
    let outer = rings.next().expect("영역의 원래 외곽을 받았습니다.")?;
    let shape = Polygon::new(outer,rings.collect::<Result<Vec<_>>>()?);
    super::super::design_edit::validate_geometry_region(&shape,"selection_ids")?;
    Ok(shape)
}

fn sources(selected: &[Value]) -> Result<Vec<&str>>
{
    let mut seen = BTreeSet::new();
    let references = selected.iter().flat_map(rings).flat_map(rows).flat_map(rows).flat_map(|quantity| rows(&quantity["source_refs"]))
        .filter_map(Value::as_str).filter(|source| seen.insert(*source)).collect::<Vec<_>>();
    if references.len() > 128
    {
        return Err(Error::Resource("결과 좌표 출처가 128개 상한을 초과했습니다.").at_field("selection_ids"));
    }
    Ok(references)
}

fn offset(shape: &Polygon, values: &Value) -> Result<MultiPolygon>
{
    let distance = transform::number(&values["distance_mm"],"distance_mm")?;
    let limit = transform::number(&values["mitre_limit"],"mitre_limit")?;
    if distance == 0.0 || distance.abs() > transform::MAX_MM || !(1.0..=100.0).contains(&limit)
    {
        return Err(Error::Unit("오프셋은 0이 아닌 1000000 mm 이내이고 모서리 한계는 1~100입니다.").at_field("distance_mm"));
    }
    let mitre = match values["join"].as_str()
    {
        Some("bevel") => None,
        Some("mitre") => Some(limit),
        _ => return Err(Error::Unsupported("mitre 또는 bevel 모서리를 선택하십시오.").at_field("join")),
    };
    let strips = boundary_strips(shape,distance,mitre)?;
    let offset = unary_union(strips.iter());
    Ok(if distance > 0.0 {shape.union(&offset)} else {shape.difference(&offset)})
}

/// @brief 경계의 평행 띠와 꼭짓점의 실제 직선 이음으로 양방향 오프셋을 계산한다.
fn boundary_strips(shape: &Polygon, distance: f64, mitre: Option<f64>) -> Result<Vec<Polygon>>
{
    let mut strips = Vec::new();
    for (index,ring) in std::iter::once(shape.exterior()).chain(shape.interiors()).enumerate()
    {
        let vertices = canonical(ring,index > 0);
        let directions = vertices.iter().zip(vertices.iter().cycle().skip(1)).map(|(&a,&b)| {
            let delta = b-a;
            let length = delta.x.hypot(delta.y);
            if length == 0.0
            {
                return Err(Error::Geometry("오프셋 외곽에 길이가 없는 변이 있습니다.").at_field("operation"));
            }
            Ok(delta/length)
        }).collect::<Result<Vec<_>>>()?;
        let mut push = |points: Vec<Coord>| {
            let ring = Polygon::new(LineString::new(points),Vec::new());
            if ring.signed_area() < 0.0
            {
                let mut reversed = ring.exterior().0.clone();
                reversed.reverse();
                strips.push(Polygon::new(LineString::new(reversed),Vec::new()));
            }
            else if ring.signed_area() > 0.0
            {
                strips.push(ring);
            }
        };
        let normal = |direction: Coord| Coord {x:direction.y*distance,y:-direction.x*distance};
        for (i,&a) in vertices.iter().enumerate()
        {
            let b = vertices[(i+1)%vertices.len()];
            let to = directions[i];
            let right = normal(to);
            push(vec![a,b,b+right,a+right]);
            let from = directions[(i+vertices.len()-1)%vertices.len()];
            let turn = from.x*to.y-from.y*to.x;
            if turn*distance > 0.0
            {
                let left = normal(from);
                let mut join = vec![a,a+left];
                if let Some(limit) = mitre
                {
                    join.extend(mitre_points(a,left,right,from,to,distance.abs()*limit)?);
                }
                join.push(a+right);
                push(join);
            }
        }
    }
    Ok(strips)
}

fn mitre_points(vertex: Coord,left: Coord,right: Coord,incoming: Coord,outgoing: Coord,limit: f64) -> Result<Vec<Coord>>
{
    let vector = left+right;
    let length = vector.x.hypot(vector.y);
    if length == 0.0
    {
        return Err(Error::Geometry("오프셋 모서리의 이등분선을 계산할 수 없습니다.").at_field("operation"));
    }
    let bisector = vector/length;
    let dot = |a: Coord,b: Coord| a.x*b.x+a.y*b.y;
    let base = dot(bisector,left);
    let radius = left.x.hypot(left.y);
    if base > 0.0 && radius*radius/base <= limit
    {
        return Ok(vec![vertex+bisector*(radius*radius/base)]);
    }
    let before = dot(bisector,incoming);
    let after = dot(bisector,outgoing*(-1.0));
    if before <= 0.0 || after <= 0.0
    {
        return Ok(Vec::new());
    }
    let cap_left = left+incoming*((limit-base)/before);
    let cap_right = right-outgoing*((limit-dot(bisector,right))/after);
    Ok(vec![vertex+cap_left,vertex+cap_right])
}

fn boolean(shapes: &[Polygon], operation: &str) -> Result<MultiPolygon>
{
    let mut result = MultiPolygon(vec![shapes[0].clone()]);
    for shape in &shapes[1..]
    {
        result = match operation
        {
            "union" => result.union(shape),
            "difference" => result.difference(shape),
            "intersection" =>
            {
                let next = result.intersection(shape);
                if next.0.is_empty()
                {
                    return Ok(next);
                }
                check_contact(&result,shape,&next)?;
                next
            }
            _ => return Err(Error::Unsupported("지원하지 않는 평면 연산입니다.")),
        };
        if result.0.iter().map(|part|
            part.exterior().0.len()+part.interiors().iter().map(|ring| ring.0.len()).sum::<usize>()).sum::<usize>() > 65_536
        {
            return Err(Error::Resource("평면 연산의 중간 영역 또는 좌표 상한을 초과했습니다.").at_field("operation"));
        }
    }
    Ok(result)
}

/// @brief 면과 함께 생긴 독립 선·점 조각을 버리지 않고 실제 교차 결과를 차단한다.
fn check_contact(first: &MultiPolygon, second: &Polygon, area: &MultiPolygon) -> Result<()>
{
    let boundary = |polygon: &Polygon| polygon.exterior().lines().chain(polygon.interiors().iter().flat_map(LineString::lines)).collect::<Vec<Line>>();
    let right = boundary(second);
    let mut tolerance_area: Option<MultiPolygon> = None;
    for polygon in &first.0
    {
        for left in boundary(polygon)
        {
            for right in &right
            {
                let allowed = match line_intersection(left,*right)
                {
                    Some(LineIntersection::SinglePoint {intersection,..}) =>
                        Euclidean.distance(&Point::from(intersection),area) <= BOUNDARY_EPSILON_MM,
                    Some(LineIntersection::Collinear {intersection}) =>
                    {
                        area.relate(&intersection).is_covers() ||
                            tolerance_area.get_or_insert_with(|| area.buffer(BOUNDARY_EPSILON_MM)).relate(&intersection).is_covers()
                    }
                    None => true,
                };
                if !allowed
                {
                    return Err(Error::Geometry("결과에 별도 선이나 점이 남습니다.").at_field("operation"));
                }
            }
        }
    }
    Ok(())
}


struct Region
{
    outer: Vec<Coord>,
    holes: Vec<Vec<Coord>>,
}

impl Region
{
    fn read(polygon: &Polygon) -> Result<Self>
    {
        let outer = canonical(polygon.exterior(),false);
        let mut holes = polygon.interiors().iter().map(|hole| canonical(hole,true)).collect::<Vec<_>>();
        if holes.len() > 8 || outer.len()+holes.iter().map(Vec::len).sum::<usize>() > 64
        {
            return Err(Error::Resource("결과 영역이 64점/8구멍 저장 한계를 초과했습니다.").at_field("operation"));
        }
        if std::iter::once(&outer).chain(&holes).flatten().any(|point|
            [point.x,point.y].iter().any(|value| !value.is_finite() || value.abs() > transform::MAX_MM))
        {
            return Err(Error::Resource("결과 좌표가 정밀 편집 범위를 벗어났습니다.").at_field("operation"));
        }
        if !polygon.is_valid()
        {
            return Err(Error::Geometry("유효한 도체 영역을 만들 수 없습니다.").at_field("operation"));
        }
        super::super::design_edit::validate_geometry_region(polygon,"operation")?;
        holes.sort_by(|a,b| compare_ring(a,b));
        Ok(Self {outer,holes})
    }

    fn compare(first: &Self, second: &Self) -> Ordering
    {
        compare_ring(&first.outer,&second.outer).then_with(|| first.holes.iter().zip(&second.holes)
            .map(|(a,b)| compare_ring(a,b)).find(|order| !order.is_eq()).unwrap_or_else(|| first.holes.len().cmp(&second.holes.len())))
    }

    fn quantities(&self, ring: &[Coord], sources: &[&str]) -> Value
    {
        json!(ring.iter().map(|point| [point.x,point.y].map(|value| json!({"value_si":value*0.001,
            "dimension":"length","display_unit":"mm","status":"user_entered","source_refs":sources}))).collect::<Vec<_>>())
    }
}

fn compare_point(a: &Coord, b: &Coord) -> Ordering
{
    a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y))
}

fn compare_ring(first: &[Coord], second: &[Coord]) -> Ordering
{
    first.iter().zip(second).map(|(a,b)| compare_point(a,b)).find(|order| !order.is_eq())
        .unwrap_or_else(|| first.len().cmp(&second.len()))
}

fn canonical(ring: &LineString, clockwise: bool) -> Vec<Coord>
{
    let mut points = ring.0[..ring.0.len().saturating_sub(1)].to_vec();
    if (Polygon::new(ring.clone(),Vec::new()).signed_area() < 0.0) != clockwise
    {
        points.reverse();
    }
    for point in &mut points
    {
        point.x += 0.0;
        point.y += 0.0;
    }
    if let Some((start,_)) = points.iter().enumerate().min_by(|(_,a),(_,b)| compare_point(a,b))
    {
        points.rotate_left(start);
    }
    points
}

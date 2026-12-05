//! @brief 봉인한 제조사 동박을 명시 배치, 기판과 기존 전도층에 적용할 후보로 구성한다.

use super::*;
use crate::project::canvas_scene::{point as document_point,quantity as document_quantity};
use crate::project::network_import::quantity::finite_input_si;
use crate::project::pcb_import::manufacturing::{Point,distance};
use crate::project::pcb_import::manufacturing::regions::polygon;
use geo::{Polygon,Relate,Validation};

const BOARD_TOLERANCE_MM: f64 = 1e-8;
const BAD_PLACEMENT: Error = Error::Geometry("가져올 제조사 동박이 현재 기판 외곽을 벗어납니다.");

enum Outline
{
    Rectangle([f64;2]),
    Circle {center: Point,radius: f64},
    Polygon(Polygon<f64>),
}

struct Placement
{
    origin: Point,
    sin: f64,
    cos: f64,
}

/// @brief 원문 도체를 기존 설계에 추가하고 출처 ID와 새 객체 ID의 대응을 반환한다.
pub(super) fn append(before: &Value, candidate: &mut Value, mapping: &Mapping<'_>, upload: Uuid, data: &Value)
    -> Result<Vec<Value>>
{
    let placement = Placement::parse(mapping.placement)?;
    let anchor = coordinate(&data["placement_anchor_mm"])?;
    let outline = Outline::from_document(before)?;
    let rows = data["regions"].as_array().filter(|rows| !rows.is_empty() && rows.len() <= 128)
        .ok_or(Error::Integrity("봉인한 제조사 보고서에 실제 동박 영역이 필요합니다."))?;
    let net = mapping.net("")?;
    let known_layers: BTreeSet<_> = before["stackup"].as_array().into_iter().flatten()
        .filter(|layer| layer["role"] == "conductor").filter_map(|layer| layer["id"].as_str()).collect();
    let mut targets = BTreeMap::new();
    let mut used = BTreeSet::new();
    for row in rows
    {
        let source = field(&row["layer"])?;
        if targets.contains_key(source)
        {
            continue;
        }
        let target = mapping.layer(source)?;
        if !known_layers.contains(target) || !used.insert(target)
        {
            return Err(Error::Conflict("공급사 도체층을 서로 다른 기존 도체층에 대응하십시오."));
        }
        targets.insert(source,target);
    }
    let geometry = candidate["geometry"].as_array_mut().ok_or(Error::Schema("프로젝트의 기존 도형 목록이 필요합니다."))?;
    let mut names: BTreeSet<_> = geometry.iter().filter_map(|row| row["name"].as_str().map(str::to_owned)).collect();
    let mut ids: BTreeSet<_> = geometry.iter().filter_map(|row| row["id"].as_str().map(str::to_owned)).collect();
    let label = field(&data["card"]["label"])?.split(" / ").next().expect("제조사 카드의 제목");
    let mut bindings = Vec::new();
    for row in rows
    {
        let source = field(&row["source_id"])?;
        let id = Uuid::new_v5(&upload,format!("{source}:geometry").as_bytes());
        if !ids.insert(id.to_string())
        {
            return Err(Error::Conflict("같은 PCB 원문의 편집 객체가 이미 있습니다."));
        }
        let mut loops = vec![placement.boundary(&row["outer_mm"],anchor)?];
        let holes = row["holes_mm"].as_array().filter(|holes| holes.len() <= 8)
            .ok_or(Error::Integrity("봉인한 도체의 절연 구멍 목록이 다릅니다."))?;
        for hole in holes
        {
            loops.push(placement.boundary(hole,anchor)?);
        }
        if loops.iter().map(Vec::len).sum::<usize>() > 64 || !outline.contains(&loops[0])?
            || !polygon(loops.clone()).is_some_and(|shape| shape.is_valid())
        {
            return Err(BAD_PLACEMENT);
        }
        let name = unique_name(&mut names,&format!("{label} {}",field(&row["label"])?));
        let outer = model_boundary(&loops[0]);
        let holes: Vec<_> = loops[1..].iter().map(|hole| model_boundary(hole)).collect();
        geometry.push(json!({"id":id,"name":name,"kind":"planar_region","role":"conductor","frame_id":mapping.frame,
            "layer_id":targets[field(&row["layer"])?],"net_id":net,"material_ref":null,"source_ref":format!("pcb-import:{upload}#{source}"),
            "include_in_em":false,"include_in_export":true,"outer":outer,"holes":holes}));
        bindings.push(json!({"source_object_id":source,"collection":"geometry","id":id}));
    }
    geometry.sort_by(|first,second| first["id"].as_str().cmp(&second["id"].as_str()));
    Ok(bindings)
}

fn unique_name(names: &mut BTreeSet<String>, base: &str) -> String
{
    let mut name = base.to_owned();
    let mut sequence = 1;
    while !names.insert(name.clone())
    {
        name = format!("{base} {sequence:02}");
        sequence += 1;
    }
    name
}

fn model_boundary(points: &[Point]) -> Vec<Value>
{
    points.iter().map(|&[x,y]| json!([quantity(x),quantity(y)])).collect()
}

fn quantity(mm: f64) -> Value
{
    json!({"value_si":mm*0.001,"dimension":"length","display_unit":"mm","status":"source_default","source_refs":[]})
}

impl Placement
{
    fn parse(value: &Value) -> Result<Self>
    {
        if !fields(value,&["origin","rotation"]) || value["origin"].as_array().is_none_or(|origin| origin.len() != 2)
        {
            return Err(Error::Schema("제조사 패턴의 X/Y 및 회전을 명시하십시오."));
        }
        let origin = [finite_input_si(&value["origin"][0],"length")?*1000.0,
            finite_input_si(&value["origin"][1],"length")?*1000.0];
        let (sin,cos) = finite_input_si(&value["rotation"],"angle")?.sin_cos();
        Ok(Self {origin,sin,cos})
    }

    fn boundary(&self, value: &Value, anchor: Point) -> Result<Vec<Point>>
    {
        let rows = value.as_array().filter(|rows| (3..=64).contains(&rows.len()))
            .ok_or(Error::Integrity("봉인 원문의 폐곡선에는 3~64개 정점이 필요합니다."))?;
        rows.iter().map(|row| {
            let [x,y] = coordinate(row)?;
            let [x,y] = [x-anchor[0],y-anchor[1]];
            let mapped = [x*self.cos-y*self.sin+self.origin[0],x*self.sin+y*self.cos+self.origin[1]];
            if mapped.iter().any(|value| !value.is_finite() || value.abs() > 1e9)
            {
                return Err(BAD_PLACEMENT);
            }
            Ok(mapped)
        }).collect()
    }
}

impl Outline
{
    fn from_document(document: &Value) -> Result<Self>
    {
        let data = &document["board"]["outline"];
        let length = |name| document_quantity(document,&data[name],"length","mm");
        match data["kind"].as_str().unwrap_or("rectangle")
        {
            "rectangle" => Ok(Self::Rectangle([length("width")?,length("height")?])),
            "circle" => Ok(Self::Circle {center:document_point(document,&data["center"])?,radius:length("radius")?}),
            "polygon" =>
            {
                let points = data["outer"].as_array().ok_or(BAD_PLACEMENT)?.iter().map(|point| document_point(document,point))
                    .collect::<Result<Vec<_>>>()?;
                let polygon = polygon(vec![points]).filter(Validation::is_valid).ok_or(BAD_PLACEMENT)?;
                Ok(Self::Polygon(polygon))
            }
            _ => Err(Error::Unsupported("제조사 동박 배치에서 기판 외곽 형식을 지원하지 않습니다.")),
        }
    }

    fn contains(&self, outer: &[Point]) -> Result<bool>
    {
        match self
        {
            Self::Rectangle([width,height]) => Ok(outer.iter().all(|&[x,y]| {
                x >= -BOARD_TOLERANCE_MM && y >= -BOARD_TOLERANCE_MM
                    && x <= *width+BOARD_TOLERANCE_MM && y <= *height+BOARD_TOLERANCE_MM
            })),
            Self::Circle {center,radius} => Ok(outer.iter().all(|&point| distance(point,*center) <= radius+BOARD_TOLERANCE_MM)),
            Self::Polygon(board) =>
            {
                let placed = polygon(vec![outer.to_vec()]).ok_or(BAD_PLACEMENT)?;
                Ok(placed.is_valid() && board.relate(&placed).matches("T**FF*FF*").unwrap_or_default())
            }
        }
    }
}

fn coordinate(value: &Value) -> Result<Point>
{
    let invalid = Error::Integrity("PCB 원문에 유한한 mm 평면 좌표가 필요합니다.");
    let values = value.as_array().filter(|items| items.len() == 2).ok_or(invalid)?;
    let coordinate = |axis: usize| values[axis].as_f64().filter(|number| number.is_finite() && number.abs() <= 1e6)
        .ok_or(Error::Integrity("PCB 원문의 좌표가 유한 범위를 벗어났습니다."));
    Ok([coordinate(0)?,coordinate(1)?])
}

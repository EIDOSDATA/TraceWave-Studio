//! @brief 모델에 연관된 읽기 치수와 원래 수량의 명시 편집을 제공한다.

use super::{transform, *};
use crate::project::network_import::quantity::unit_scale;

struct Descriptor
{
    key: &'static str,
    label: &'static str,
    field: &'static str,
    index: Option<usize>,
    unit: &'static str,
}

impl Descriptor
{
    const fn scalar(key: &'static str, label: &'static str, field: &'static str, unit: &'static str) -> Self
    {
        Self {key,label,field,index:None,unit}
    }

    const fn pad(key: &'static str, label: &'static str, index: usize) -> Self
    {
        Self {key,label,field:"size",index:Some(index),unit:"mm"}
    }

    fn path(&self, geometry: &Value) -> String
    {
        let id = geometry["id"].as_str().unwrap_or_default();
        self.index.map_or_else(|| format!("geometry.{id}.{}",self.field),|axis| format!("geometry.{id}.{}.{axis}",self.field))
    }

    fn value<'a>(&self, geometry: &'a Value) -> &'a Value
    {
        let stored = &geometry[self.field];
        self.index.map_or(stored,|axis| &stored[axis])
    }

    fn value_mut<'a>(&self, geometry: &'a mut Value) -> &'a mut Value
    {
        let stored = &mut geometry[self.field];
        if let Some(axis) = self.index
        {
            return &mut stored[axis];
        }
        stored
    }
}

const LINE: &[Descriptor] = &[Descriptor::scalar("line.width","선폭","width","mm")];
const ARC: &[Descriptor] = &[
    Descriptor::scalar("arc.radius","중심선 반지름","radius","mm"),
    Descriptor::scalar("arc.width","선폭","width","mm"),
    Descriptor::scalar("arc.start_angle","시작각","start_angle","deg"),
    Descriptor::scalar("arc.sweep_angle","부호 있는 회전량","sweep_angle","deg"),
];
const PAD_ROUND: &[Descriptor] = &[Descriptor::pad("pad.diameter","패드 지름",0)];
const PAD: &[Descriptor] = &[
    Descriptor::pad("pad.width","패드 폭",0),Descriptor::pad("pad.height","패드 높이",1),
    Descriptor::scalar("pad.rotation","패드 회전각","rotation","deg"),
];
const VIA: &[Descriptor] = &[
    Descriptor::scalar("via.finished_hole_diameter","완성 구멍 지름","finished_hole_diameter","mm"),
    Descriptor::scalar("via.plating_thickness","도금 두께","plating_thickness","mm"),
    Descriptor::scalar("via.tool_hole_diameter","드릴 지름","tool_hole_diameter","mm"),
];

fn descriptors(geometry: &Value) -> &'static [Descriptor]
{
    match geometry["kind"].as_str()
    {
        Some("line_path") => LINE,
        Some("arc_path") => ARC,
        Some("pad") if geometry["pad_shape"] == "circle" => PAD_ROUND,
        Some("pad") => PAD,
        Some("via") => VIA,
        _ => &[],
    }
}

fn anchors(document: &Value, geometry: &Value) -> Vec<[f64;2]>
{
    let points = match geometry["kind"].as_str()
    {
        Some("line_path") => vec![&geometry["start"],&geometry["end"]],
        Some("planar_region") => vec![&geometry["outer"][0]],
        _ => vec![&geometry["center"]],
    };
    points.into_iter().map(|item| transform::point(document,item)).collect::<Result<Vec<_>>>().unwrap_or_default()
}

const READ_ONLY: &str = "모델에서 계산한 읽기 전용 치수입니다.";

fn derived(key: &str, label: &str, value: Option<f64>, unit: &str, anchors: &[[f64;2]], kind: &str, reason: &str) -> Value
{
    json!({"key":key,"label":label,"value":value,"unit":unit,"status":"derived","editable":reason.is_empty(),"parameter_id":null,
        "field_path":null,"kind":kind,"anchors_mm":anchors,"binding_supported":false,"read_only_reason":reason,"source_refs":[]})
}

fn length([x1,y1]: [f64;2], [x2,y2]: [f64;2]) -> f64
{
    (x2-x1).hypot(y2-y1)
}

fn display(document: &Value, scalar: &Value, unit: &str) -> Option<f64>
{
    transform::value(document,scalar,unit,"geometry").ok()
}

/// @brief 객체의 실제 수량과 연관 치수를 현재 개정에서 계산한다.
pub(super) fn view(document: &Value, geometry: &Value) -> Vec<Value>
{
    let anchors = anchors(document,geometry);
    let mut result = Vec::new();
    if geometry["kind"] == "line_path"
    {
        let known = match anchors.as_slice()
        {
            [start,end] => Some(length(*start,*end)),
            _ => None,
        };
        let reason = if known.is_none()
        {
            "끝점 좌표가 미정입니다."
        }
        else if rows(&geometry["end"]).iter().any(|item| item.get("parameter_id").is_some() || item["value_si"].is_null())
        {
            "끝점이 매개변수에 연결되어 있습니다. 해당 매개변수를 편집하십시오."
        }
        else
        {
            ""
        };
        let mut row = derived("line.length","중심선 길이",known,"mm",&anchors,"linear",reason);
        if known.is_none()
        {
            row["status"] = json!("missing");
        }
        result.push(row);
    }
    for descriptor in descriptors(geometry)
    {
        result.push(direct(document,geometry,descriptor,&anchors));
    }
    match geometry["kind"].as_str()
    {
        Some("arc_path") =>
        {
            let value = display(document,&geometry["radius"],"mm").zip(display(document,&geometry["sweep_angle"],"rad"))
                .map(|(radius,sweep)| radius*sweep.abs());
            result.push(derived("arc.length","중심선 원호 길이",value,"mm",&anchors,"linear",READ_ONLY));
        }
        Some("planar_region") =>
        {
            if let Ok((area,perimeter)) = region(document,geometry)
            {
                result.push(derived("region.area","구멍을 뺀 도체 면적",Some(area),"mm^2",&anchors,"scalar",READ_ONLY));
                result.push(derived("region.perimeter","구멍 포함 경계 길이",Some(perimeter),"mm",&anchors,"linear",READ_ONLY));
            }
        }
        _ => (),
    }
    result
}

fn direct(document: &Value, geometry: &Value, descriptor: &Descriptor, anchors: &[[f64;2]]) -> Value
{
    let raw = descriptor.value(geometry);
    let bound = raw["parameter_id"].as_str();
    let quantity = bound.map_or(raw,|id| &document["parameters"][id]["quantity"]);
    let value = display(document,raw,descriptor.unit);
    let outside = !quantity["value_si"].is_null() && value.is_none();
    let status = if outside {"unsupported"} else {quantity["status"].as_str().unwrap_or("missing")};
    let reason = match (outside,bound,value)
    {
        (true,_,_) => "기존 수량이 정밀 표시 범위를 벗어났습니다. 원본은 속성에서 확인하십시오.",
        (_,Some(_),_) => "매개변수 속성에서 값을 편집하십시오.",
        (_,_,None) => "미정 수량입니다. 값을 명시적으로 입력할 수 있습니다.",
        _ => "",
    };
    let mut points = anchors.to_vec();
    let kind = match (descriptor.key,descriptor.unit,anchors,value)
    {
        ("arc.radius",_,[center,..],Some(radius)) =>
        {
            if let Some(angle) = display(document,&geometry["start_angle"],"rad")
            {
                let point = [center[0]+radius*angle.cos(),center[1]+radius*angle.sin()];
                if point.iter().all(|coordinate| coordinate.abs() <= transform::MAX_MM)
                {
                    points.push(point);
                }
            }
            "radial"
        }
        (_,"deg",_,_) => "angular",
        _ => "scalar",
    };
    json!({"key":descriptor.key,"label":descriptor.label,"value":value,"unit":descriptor.unit,"status":status,
        "editable":bound.is_none(),"parameter_id":bound,"field_path":descriptor.path(geometry),"kind":kind,"anchors_mm":points,
        "binding_supported":true,"read_only_reason":reason,"source_refs":quantity["source_refs"]})
}

fn region(document: &Value, geometry: &Value) -> Result<(f64,f64)>
{
    let mut area = 0.0;
    let mut perimeter = 0.0;
    for (index,ring) in std::iter::once(&geometry["outer"]).chain(rows(&geometry["holes"])).enumerate()
    {
        let points = rows(ring).iter().map(|item| transform::point(document,item)).collect::<Result<Vec<_>>>()?;
        let mut twice_area = 0.0;
        for (left,right) in points.iter().zip(points.iter().cycle().skip(1))
        {
            twice_area += left[0]*right[1]-left[1]*right[0];
            perimeter += length(*left,*right);
        }
        area += if index == 0 {0.5} else {-0.5}*twice_area.abs();
    }
    Ok((area,perimeter))
}

pub(super) fn set(document: &Value, geometry: &Value, values: &Value) -> Result<Value>
{
    let key = values["dimension_key"].as_str().unwrap_or_default();
    let number = transform::number(&values["value"],"value")?;
    let unit = values["unit"].as_str().unwrap_or_default();
    let mut result = geometry.clone();
    if key == "line.length" && geometry["kind"] == "line_path"
    {
        let length_mm = converted(number,unit,"mm")?;
        if length_mm <= 0.0 || length_mm > transform::MAX_MM
        {
            return Err(Error::Unit("선의 길이는 양수이며 1000000 mm 이하여야 합니다.").at_field("value"));
        }
        let start = transform::point(document,&geometry["start"])?;
        let end = transform::point(document,&geometry["end"])?;
        let previous = length(start,end);
        if previous == 0.0
        {
            return Err(Error::Geometry("길이가 0인 선의 방향은 정할 수 없습니다.").at_field("dimension_key"));
        }
        for axis in 0..2
        {
            let coordinate = start[axis]+(end[axis]-start[axis])/previous*length_mm;
            transform::update(document,&mut result["end"][axis],coordinate,"mm","geometry.end")?;
        }
        return Ok(result);
    }
    let descriptor = descriptors(geometry).iter().find(|row| row.key == key)
        .ok_or_else(|| Error::Unsupported("편집 가능한 치수를 선택하십시오.").at_field("dimension_key"))?;
    let next = converted(number,unit,descriptor.unit)?;
    if descriptor.unit == "mm" && next.abs() > transform::MAX_MM
    {
        return Err(Error::Resource("치수가 정밀 편집 상한 1000000 mm를 초과했습니다.").at_field("value"));
    }
    let scale = unit_scale(descriptor.unit, if descriptor.unit == "mm" {"length"} else {"angle"})
        .expect("치수 정의의 표시 단위를 검증했습니다.");
    let target = descriptor.value_mut(&mut result);
    if target.get("parameter_id").is_some() || key == "pad.diameter" && geometry["size"][1].get("parameter_id").is_some()
    {
        return Err(Error::Conflict("결합된 치수는 원래 매개변수에서 편집하십시오.").at_field("dimension_key"));
    }
    transform::update_si(target,next*scale);
    if key == "pad.diameter"
    {
        transform::update_si(&mut result["size"][1],next*scale);
    }
    Ok(result)
}

fn converted(value: f64, source: &str, unit: &str) -> Result<f64>
{
    let dimension = if unit == "mm" {"length"} else {"angle"};
    let scale = unit_scale(source,dimension).ok_or_else(|| Error::Unit("치수와 입력 단위의 물리 차원이 다릅니다.").at_field("unit"))?;
    let target = unit_scale(unit,dimension).expect("치수 정의의 표시 단위가 있습니다.");
    let value = (value*scale)/target;
    if !value.is_finite() || !(value*target).is_finite()
    {
        return Err(Error::Unit("치수를 유한한 원래 단위로 환산할 수 없습니다.").at_field("unit"));
    }
    Ok(value)
}

pub(super) fn bind(document: &Value, geometry: &Value, values: &Value) -> Result<Value>
{
    let key = values["dimension_key"].as_str().unwrap_or_default();
    let id = identity(&values["parameter_id"])?;
    let descriptor = descriptors(geometry).iter().find(|row| row.key == key)
        .ok_or_else(|| Error::Conflict("직접 치수와 기존 매개변수를 선택하십시오.").at_field("parameter_id"))?;
    let binding = json!({"parameter_id":id});
    transform::value(document,&binding,descriptor.unit,"parameter_id")?;
    let mut result = geometry.clone();
    *descriptor.value_mut(&mut result) = binding.clone();
    if key == "pad.diameter"
    {
        result["size"][1] = binding;
    }
    Ok(result)
}

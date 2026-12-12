//! @brief Gerber·XNC 원문의 명시 도체·기계 가공과 제조 이미지를 원자 후보에 연결한다.

use super::model::{self,Section,Store};
use super::*;
use crate::project::pcb_import::manufacturing::{Point,distance};
use crate::project::pcb_import::manufacturing::regions::polygon;
use geo::{Area,Validation};

mod drill_span;
mod profile;

const BAD_REPORT: Error = Error::Integrity("봉인 CAM 원문의 기하 레코드가 필요합니다.");
const BAD_ARTWORK: Error = Error::Unsupported("제조 이미지는 명시 flash와 닫힌 region만 수입합니다.");

/// @brief Gerber Job의 실제 순서에서 각 원문의 의미를 해석하고 결과를 한 사본에 조립한다.
pub(super) fn append(before: &Value, candidate: &mut Value, mapping: &Mapping<'_>, upload: Uuid, records: &[Value]) -> Result<Vec<Value>>
{
    if !mapping.placement.is_null()
    {
        return Err(Error::Unsupported("CAM world 좌표를 임의 재배치하지 않습니다."));
    }
    drill_span::check(before, records)?;
    let mut store = Store {document:candidate,upload,frame:mapping.frame,bindings:Vec::new()};
    for record in records
    {
        let path = field(&record["path"])?;
        let data = &record["data"];
        match data["schema"].as_str()
        {
            Some("rfad.gerber-job-read/0.1") => {}
            Some("rfad.xnc-read/0.1") => drills(&mut store,path,data)?,
            Some("rfad.gerber-read/0.1") => gerber(&mut store,before,mapping,path,data)?,
            _ => return Err(Error::Unsupported("지원하지 않는 CAM parser 자료입니다.")),
        }
    }
    store.sort_changed()?;
    Ok(store.bindings)
}

fn drills(store: &mut Store<'_>, path: &str, data: &Value) -> Result<()>
{
    let plating = data["plating"].as_str().filter(|state| matches!(*state,"plated" | "unplated" | "unknown"))
        .ok_or(BAD_REPORT)?;
    for (index,item) in rows(&data["holes"])?.iter().enumerate()
    {
        let source = format!("{path}:hole:{index}");
        let origin = source_id(&source,item);
        let reference = model::reference(store.upload,&source);
        let shape = match item["kind"].as_str()
        {
            Some("circle") => circle(model::read_point(&item["center_mm"])?,positive(&item["finished_diameter_mm"])?,&reference),
            Some("slot") =>
            {
                let (a,b) = (model::read_point(&item["start_mm"])?,model::read_point(&item["end_mm"])?);
                let center = [(a[0]+b[0])/2.0,(a[1]+b[1])/2.0];
                let width = positive(&item["finished_width_mm"])?;
                let angle = (b[1]-a[1]).atan2(b[0]-a[0]).to_degrees();
                capsule(center,distance(a,b)+width,width,angle,&reference)
            }
            _ => return Err(BAD_REPORT),
        };
        let missing = model::quantity(None,"length","mm",&reference);
        let row = json!({"shape":shape,"frame_id":store.frame,"span":{"kind":"through_base_stackup"},
            "tool_diameter":missing,"surface_cut_ids":[],"plating":{"state":plating,"thickness":missing,"material_ref":null,
            "net_id":null,"pad_ids":[]}});
        store.append_with_source(Section::Hole,&source,"",&origin,row)?;
    }
    Ok(())
}

fn gerber(store: &mut Store<'_>, before: &Value, mapping: &Mapping<'_>, path: &str, data: &Value) -> Result<()>
{
    let attrs = &data["file_attributes"];
    let function = attrs[".FileFunction"].as_array().filter(|roles| !roles.is_empty())
        .ok_or(Error::Unsupported("Gerber의 파일 역할이 명시되어야 합니다."))?;
    let role = field(&function[0])?;
    let expected = if role == "Soldermask" {"Negative"} else {"Positive"};
    if attrs[".FilePolarity"] != json!([expected])
    {
        return Err(Error::Unsupported("Gerber의 파일 역할에 대응하는 이미지 극성이 명시되어야 합니다."));
    }
    let objects = rows(&data["objects"])?;
    if role == "Profile"
    {
        return board::apply(store,path,&json!(profile::edges(objects)?));
    }
    let artwork = matches!(role,"Soldermask" | "Paste");
    if !artwork && role != "Copper"
    {
        return Err(Error::Unsupported("지원하지 않는 Gerber 파일 역할입니다."));
    }
    let target = mapping.layer(path)?;
    if artwork
    {
        verify_artwork_layer(before,target,role,function)?;
    }
    else if !before["stackup"].as_array().into_iter().flatten().any(|row| row["id"] == target && row["role"] == "conductor")
    {
        return Err(Error::Conflict("Gerber 도체를 기존 전도층에 명시 대응하십시오."));
    }
    for (index,item) in objects.iter().enumerate()
    {
        if item["polarity"] != "dark"
        {
            return Err(Error::Unsupported("clear 극성 합성을 현재 편집 모델에서 생략할 수 없습니다."));
        }
        let source = format!("{path}:object:{index}");
        let origin = source_id(&source,item);
        let reference = model::reference(store.upload,&source);
        let (section,row) = if artwork
        {
            (Section::Aperture,json!({"artwork_layer_id":target,"definition":{"mode":"explicit_shape",
                "shape":aperture(item,&reference)?}}))
        }
        else
        {
            let names = item["attributes"][".N"].as_array();
            let source_net = names.and_then(|names| names.first()).and_then(Value::as_str).unwrap_or("");
            let net = mapping.net(source_net)?;
            (Section::Geometry,copper(store.frame,item,target,net,&reference)?)
        };
        store.append_with_source(section,&source,"",&origin,row)?;
    }
    Ok(())
}

fn verify_artwork_layer(document: &Value, target: &str, role: &str, function: &[Value]) -> Result<()>
{
    let expected_role = if role == "Soldermask" {"solder_mask"} else {"solder_paste"};
    let flags = |wanted| function.iter().any(|role| role == wanted);
    let side = match (flags("Top"),flags("Bot") || flags("Bottom"))
    {
        (true,false) => "top",
        (false,true) => "bottom",
        _ => return Err(Error::Conflict("Gerber 제조 이미지의 원문 면이 필요합니다.")),
    };
    if !document["pcb"]["artwork_layers"].as_array().into_iter().flatten().any(|row| {
        row["id"] == target && row["role"] == expected_role && row["side"] == side && row["use_state"] == "used"
    })
    {
        return Err(Error::Conflict("Gerber 제조 역할·면이 명시 대상과 다릅니다."));
    }
    Ok(())
}

fn copper(frame: Uuid, item: &Value, layer: &str, net: Option<&str>, reference: &str) -> Result<Value>
{
    match item["kind"].as_str()
    {
        Some("region") =>
        {
            let mut row = model::geometry(frame,"planar_region",layer,net);
            let [outer,holes] = straight_region(&item["loops"],reference)?;
            row["outer"] = outer;
            row["holes"] = holes;
            Ok(row)
        }
        Some("stroke") =>
        {
            let edge = &item["edge"];
            let kind = if edge["kind"] == "line" {"line_path"} else {"arc_path"};
            let mut row = model::geometry(frame,kind,layer,net);
            row["width"] = model::length(positive(&item["width_mm"])?,reference);
            if kind == "line_path"
            {
                row["start"] = model::point(model::read_point(&edge["start"])?,reference);
                row["end"] = model::point(model::read_point(&edge["end"])?,reference);
            }
            else
            {
                let arc = profile::Arc::read(edge)?;
                row["center"] = model::point(arc.center,reference);
                row["radius"] = model::length(arc.radius,reference);
                row["start_angle"] = model::angle(model::number(&edge["start_deg"])?,reference);
                row["sweep_angle"] = model::angle(arc.sweep,reference);
            }
            Ok(row)
        }
        Some("flash") => flash_copper(frame,item,layer,net,reference),
        _ => Err(Error::Unsupported("지원하지 않는 Gerber 동박 도형입니다.")),
    }
}

fn flash_copper(frame: Uuid, item: &Value, layer: &str, net: Option<&str>, reference: &str) -> Result<Value>
{
    let aperture = &item["aperture"];
    let center = model::read_point(&item["center_mm"])?;
    let (x,y) = size(aperture)?;
    let kind = field(&aperture["kind"])?;
    if kind == "O" && x != y
    {
        let (dx,dy) = if y > x {(0.0,(y-x)/2.0)} else {((x-y)/2.0,0.0)};
        let mut row = model::geometry(frame,"line_path",layer,net);
        row["start"] = model::point([center[0]-dx,center[1]-dy],reference);
        row["end"] = model::point([center[0]+dx,center[1]+dy],reference);
        row["width"] = model::length(x.min(y),reference);
        return Ok(row);
    }
    let mut row = model::geometry(frame,"pad",layer,net);
    row["pad_shape"] = json!(if kind == "R" {"rectangle"} else {"circle"});
    row["center"] = model::point(center,reference);
    row["size"] = model::point([x,y],reference);
    row["rotation"] = model::angle(0.0,reference);
    Ok(row)
}

fn aperture(item: &Value, reference: &str) -> Result<Value>
{
    match item["kind"].as_str()
    {
        Some("flash") =>
        {
            let aperture = &item["aperture"];
            let center = model::read_point(&item["center_mm"])?;
            let (x,y) = size(aperture)?;
            match field(&aperture["kind"])?
            {
                "C" => Ok(circle(center,x,reference)),
                "R" => Ok(json!({"kind":"rectangle","center":model::point(center,reference),"size":model::point([x,y],reference),
                    "rotation":model::angle(0.0,reference)})),
                "O" if x == y => Ok(circle(center,x,reference)),
                "O" => Ok(capsule(center,x.max(y),x.min(y),if x > y {0.0} else {90.0},reference)),
                _ => Err(BAD_ARTWORK),
            }
        }
        Some("region") =>
        {
            let loops = rows(&item["loops"])?;
            if loops.len() == 1 && rows(&loops[0])?.iter().all(|edge| edge["kind"] == "arc")
            {
                let (center,radius) = profile::closed_circle(rows(&loops[0])?)?;
                return Ok(circle(center,2.0*radius,reference));
            }
            let [outer,holes] = straight_region(&item["loops"],reference)?;
            Ok(json!({"kind":"polygon","outer":outer,"holes":holes}))
        }
        _ => Err(BAD_ARTWORK),
    }
}

fn circle(center: Point, diameter: f64, reference: &str) -> Value
{
    json!({"kind":"circle","center":model::point(center,reference),"diameter":model::length(diameter,reference)})
}

fn capsule(center: Point, length: f64, width: f64, angle: f64, reference: &str) -> Value
{
    json!({"kind":"capsule","center":model::point(center,reference),"finished_length":model::length(length,reference),
        "finished_width":model::length(width,reference),"rotation":model::angle(angle,reference)})
}

fn size(aperture: &Value) -> Result<(f64,f64)>
{
    let sizes = &aperture["size_mm"];
    let x = positive(&sizes[0])?;
    match aperture["kind"].as_str()
    {
        Some("C") => Ok((x,x)),
        Some("R" | "O") => Ok((x,positive(&sizes[1])?)),
        _ => Err(Error::Unsupported("Gerber 원문에서 명시한 표준 개구가 필요합니다.")),
    }
}

fn straight_region(value: &Value, reference: &str) -> Result<[Value;2]>
{
    let loops = rows(value)?.iter().map(rows).collect::<Result<Vec<_>>>()?;
    if loops.iter().flat_map(|edges| edges.iter()).any(|edge| edge["kind"] != "line")
    {
        return Err(Error::Unsupported("곡선 Gerber region을 다각형으로 근사하지 않습니다."));
    }
    if !(1..=9).contains(&loops.len())
    {
        return Err(Error::Resource("CAM 폐곡선의 외곽과 구멍 수를 확인하십시오."));
    }
    let mut points = Vec::new();
    let mut count = 0;
    for loop_data in loops
    {
        count += loop_data.len();
        if loop_data.len() < 3 || count > 64
        {
            return Err(Error::Resource("CAM 폐곡선은 외곽과 구멍을 합해 최대 64개 정점이어야 합니다."));
        }
        let vertices = loop_data.iter().map(|edge| model::read_point(&edge["start"])).collect::<Result<Vec<_>>>()?;
        points.push(vertices);
    }
    if !polygon(points.clone()).is_some_and(|shape| shape.is_valid() && shape.unsigned_area() > 0.0)
    {
        return Err(Error::Geometry("Gerber 원문 동박의 닫힌 외곽과 절연 구멍을 확인하십시오."));
    }
    let mut loops = points.into_iter().map(|loop_data| {
        loop_data.into_iter().map(|point| model::point(point,reference)).collect::<Vec<_>>()
    });
    let outer = loops.next().expect("CAM 외곽 목록");
    let holes: Vec<_> = loops.collect();
    Ok([json!(outer),json!(holes)])
}

fn source_id(source: &str, item: &Value) -> String
{
    if let Some([tag]) = item["attributes"]["TraceWaveId"].as_array().map(Vec::as_slice)
        && let Some(tag) = tag.as_str().filter(|tag| (1..=64).contains(&tag.len())
            && tag.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte,b'_' | b'.' | b'-')))
    {
        return format!("{source}:TraceWaveId:{tag}");
    }
    source.to_owned()
}

fn positive(value: &Value) -> Result<f64>
{
    let number = model::number(value)?;
    if number <= 0.0
    {
        return Err(Error::Geometry("CAM 개구와 홀의 실제 양수 치수가 필요합니다."));
    }
    Ok(number)
}

fn rows(value: &Value) -> Result<&[Value]>
{
    value.as_array().map(Vec::as_slice).ok_or(BAD_REPORT)
}

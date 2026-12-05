//! @brief IPC-2581C 및 ODB++의 명시 제조 레코드를 설계 후보에 연결한다.

use super::model::{self,Section,Store};
use super::*;
use crate::project::canvas_scene::{point as stored_point,quantity as stored_quantity};
use crate::project::pcb_import::manufacturing::{Point,distance};

mod contacts;
mod regions;
mod stack;

const BAD_REPORT: Error = Error::Integrity("봉인 제조 자료의 명시 레코드가 필요합니다.");
const WIDTH_TOLERANCE_MM: f64 = 2e-6;
const POINT_TOLERANCE_MM: f64 = 3e-6;

#[derive(Default)]
pub(super) struct Options
{
    include_contacts: bool,
    adopt_stack: bool,
    include_components: bool,
    include_regions: bool,
}

impl Options
{
    /// @brief 제조 자료에만 선택 가능한 원본 항목의 참·거짓 값을 읽는다.
    pub(super) fn parse(mapping: &Value, keys: &mut Vec<&'static str>) -> Result<Self>
    {
        let mut enabled = |key| match mapping.get(key)
        {
            Some(value) =>
            {
                keys.push(key);
                value.as_bool().ok_or(Error::Schema("제조 자료 적용 선택은 참 또는 거짓이어야 합니다."))
            }
            None => Ok(false),
        };
        Ok(Self {include_contacts:enabled("include_contacts")?,adopt_stack:enabled("adopt_stack")?,
            include_components:enabled("include_components")?,include_regions:enabled("include_regions")?})
    }
}

/// @brief 기존 보드와 외곽을 대조한 뒤 명시 대상에 원래 배선을 중복 없이 연결한다.
pub(super) fn append(candidate: &mut Value, mapping: &Mapping<'_>, upload: Uuid, path: &str, data: &Value)
    -> Result<Vec<Value>>
{
    if !matches!(data["schema"].as_str(),Some("rfad.ipc2581-read/0.1" | "rfad.odbpp-read/0.1"))
        || !data["editable_profile"].is_object()
    {
        return Err(Error::Unsupported("지원하는 단일 보드의 직선 프로파일이 필요합니다."));
    }
    if !mapping.placement.is_null()
    {
        return Err(Error::Unsupported("제조 원본 배선에는 보드의 원래 좌표계를 사용하십시오."));
    }
    let mut store = Store {document:candidate,upload,frame:mapping.frame,bindings:Vec::new()};
    let profile = &data["editable_profile"];
    let edges: Vec<_> = std::iter::once(&profile["outer_mm"]).chain(rows(&profile["cutouts_mm"])?).map(|outline| {
        json!({"kind":"rect","outer_mm":outline})
    }).collect();
    board::apply(&mut store,path,&json!(edges))?;
    let options = &mapping.fabrication;
    if options.adopt_stack
    {
        stack::adopt(&mut store,mapping,optional_rows(data,"editable_stack")?)?;
    }
    let apply_copper = options.include_contacts || options.include_regions || !mapping.layers.is_empty() || !mapping.nets.is_empty();
    if apply_copper
    {
        let pads = selected_rows(data,"editable_pads",options.include_contacts)?;
        let holes = selected_rows(data,"editable_holes",options.include_contacts)?;
        let regions = selected_rows(data,"editable_regions",options.include_regions)?;
        if options.include_regions && regions.is_empty()
        {
            return Err(Error::Unsupported("원본에서 적용할 채움 동박을 확인하지 못했습니다."));
        }
        let traces = optional_rows(data,"editable_traces")?;
        verify_mapping(mapping,traces,pads,holes,regions)?;
        regions::append(&mut store,mapping,regions)?;
        let pad_ids = contacts::append(&mut store,mapping,pads,holes)?;
        if options.include_components
        {
            contacts::placements(&mut store,optional_rows(data,"editable_components")?,&pad_ids)?;
        }
        for item in traces
        {
            trace(&mut store,mapping,item)?;
        }
    }
    else if options.include_components
    {
        contacts::placements(&mut store,optional_rows(data,"editable_components")?,&BTreeMap::new())?;
    }
    store.sort_changed()?;
    Ok(store.bindings)
}

fn verify_mapping(mapping: &Mapping<'_>, traces: &[Value], pads: &[Value], holes: &[Value], regions: &[Value]) -> Result<()>
{
    let mut layers = BTreeSet::new();
    let mut nets = BTreeSet::new();
    for feature in traces.iter().chain(pads).chain(regions)
    {
        layers.insert(field(&feature["layer"])?);
        nets.insert(source_net(feature)?);
    }
    for hole in holes
    {
        for name in rows(&hole["span"])?
        {
            layers.insert(field(name)?);
        }
        if hole["plating"] == "plated"
        {
            nets.insert(source_net(hole)?);
        }
    }
    let targets = mapping.layers.values().collect::<BTreeSet<_>>();
    if layers.iter().copied().ne(mapping.layers.keys().copied()) || nets.iter().copied().ne(mapping.nets.keys().copied())
        || targets.len() != layers.len()
    {
        return Err(Error::Conflict("지원 도체 및 홀의 원문 층과 넷을 각각 대응하십시오."));
    }
    Ok(())
}

fn trace(store: &mut Store<'_>, mapping: &Mapping<'_>, item: &Value) -> Result<()>
{
    let source = field(&item["source_id"])?;
    let layer = conductor(store.document,mapping,field(&item["layer"])?)?;
    let net = mapping.net(source_net(item)?)?;
    let width = model::number(&item["width_mm"])?;
    let kind = field(&item["kind"])?;
    let reference = model::reference(store.upload,source);
    let mut row = model::geometry(store.frame,kind,layer,net);
    row["width"] = model::length(width,&reference);
    match kind
    {
        "line_path" =>
        {
            row["start"] = model::point(model::read_point(&item["start_mm"])?,&reference);
            row["end"] = model::point(model::read_point(&item["end_mm"])?,&reference);
        }
        "arc_path" =>
        {
            row["center"] = model::point(model::read_point(&item["center_mm"])?,&reference);
            row["radius"] = model::length(model::number(&item["radius_mm"])?,&reference);
            row["start_angle"] = model::angle(model::number(&item["start_angle_deg"])?,&reference);
            row["sweep_angle"] = model::angle(model::number(&item["sweep_angle_deg"])?,&reference);
        }
        _ => return Err(BAD_REPORT),
    }
    let points = samples(store.document,&row)?;
    let matched = matching_trace(store.document,&row,points,width)?;
    if let Some(existing) = matched
    {
        let id = identity(&existing["id"])?;
        store.bind(source,"geometry",id);
    }
    else
    {
        store.append(Section::Geometry,source,"",row)?;
    }
    Ok(())
}

/// @brief 기존 전도층만 제조 배선의 대상으로 인정한다.
fn conductor<'a>(document: &Value, mapping: &Mapping<'a>, source: &str) -> Result<&'a str>
{
    let target = mapping.layer(source)?;
    if !rows(&document["stackup"])?.iter().any(|row| row["id"] == target && row["role"] == "conductor")
    {
        return Err(Error::Conflict("도체를 제조 이미지 층으로 대응할 수 없습니다."));
    }
    Ok(target)
}

fn matching_trace<'a>(document: &'a Value, row: &Value, points: [Point;3], width: f64) -> Result<Option<&'a Value>>
{
    let mut matches = rows(&document["geometry"])?.iter().filter(|other| {
        ["kind","layer_id","frame_id"].iter().all(|&key| row[key] == other[key])
            && stored_quantity(document,&other["width"],"length","mm").is_ok_and(|v| (v-width).abs() <= WIDTH_TOLERANCE_MM)
            && samples(document,other).is_ok_and(|existing| {
                let same = |candidate: [Point;3]| points.iter().zip(candidate).all(|(&a,b)| distance(a,b) <= POINT_TOLERANCE_MM);
                same(existing) || same([existing[2],existing[1],existing[0]])
            })
    });
    let first = matches.next();
    if first.is_some_and(|other| row["net_id"] != other["net_id"]) || matches.next().is_some()
    {
        return Err(Error::Conflict("겹치는 기존 배선의 넷이나 객체가 유일하지 않습니다."));
    }
    Ok(first)
}

/// @brief 원호의 같은 끝점 사이에서 다른 방향으로 돈 경우를 중간점으로 구별한다.
fn samples(document: &Value, row: &Value) -> Result<[Point;3]>
{
    if row["kind"] == "line_path"
    {
        let a = stored_point(document,&row["start"])?;
        let b = stored_point(document,&row["end"])?;
        return Ok([a,[(a[0]+b[0])/2.0,(a[1]+b[1])/2.0],b]);
    }
    let center = stored_point(document,&row["center"])?;
    let radius = stored_quantity(document,&row["radius"],"length","mm")?;
    let start = stored_quantity(document,&row["start_angle"],"angle","deg")?;
    let sweep = stored_quantity(document,&row["sweep_angle"],"angle","deg")?;
    Ok([0.0,0.5,1.0].map(|fraction| {
        let (sin,cos) = (start+sweep*fraction).to_radians().sin_cos();
        [center[0]+radius*cos,center[1]+radius*sin]
    }))
}

fn optional_rows<'a>(data: &'a Value, key: &str) -> Result<&'a [Value]>
{
    data.get(key).map_or(Ok(&[]),rows)
}

fn selected_rows<'a>(data: &'a Value, key: &str, enabled: bool) -> Result<&'a [Value]>
{
    if enabled
    {
        return optional_rows(data,key);
    }
    Ok(&[])
}

fn source_net(row: &Value) -> Result<&str>
{
    row["net"].as_str().ok_or(BAD_REPORT)
}

fn rows(value: &Value) -> Result<&[Value]>
{
    value.as_array().map(Vec::as_slice).ok_or(BAD_REPORT)
}

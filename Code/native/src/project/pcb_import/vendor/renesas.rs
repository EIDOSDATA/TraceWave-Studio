//! @brief Renesas AN-B-027의 닫힌 평면 DXF 동박과 명시 원호를 읽는다.

use super::geometry::{Copper,polygon};
use super::{Error,Result,loss};
use super::super::manufacturing::{Point,number,point};
use geo::{Area,Validation};
use serde_json::{Value,json};
use std::collections::{BTreeMap,BTreeSet};

const CHORD_ERROR_MM: f64 = 0.002;
const MAX_CODE_LINES: usize = 50_000;
const MAX_ARC_SEGMENTS: f64 = 256.0;
const BAD_VERTEX: Error = Error::Geometry("Renesas DXF 동박의 꼭짓점을 읽을 수 없습니다.");

struct Entity<'a>
{
    kind: &'a str,
    fields: BTreeMap<&'a str,&'a str>,
}

#[derive(Clone,Copy)]
struct Vertex
{
    point: Point,
    bulge: f64,
}

/// @brief 검토한 mm 원문에서 평면 동박만 복원하고 모든 생략 층을 보고한다.
pub(super) fn read<'a>(raw: &[u8], member: &'a str, losses: &mut Vec<Value>) -> Result<Vec<Copper<'a>>>
{
    let records = entities(raw)?;
    let mut copper = Vec::new();
    let mut skipped = BTreeSet::new();
    let mut arcs = 0;
    let mut records = records.iter().peekable();
    while let Some(record) = records.next()
    {
        let (layer,side) = match record.fields.get("8").copied()
        {
            Some("ET_TOP") => ("ET_TOP","top"),
            Some("TOP") => ("TOP","top"),
            Some("ET_BOTTOM") => ("ET_BOTTOM","bottom"),
            Some("BOTTOM") => ("BOTTOM","bottom"),
            Some(name) =>
            {
                skipped.insert(name.to_owned());
                continue;
            }
            None => continue,
        };
        if record.kind == "INSERT" && let Some(symbol @ ("V55H20" | "C100")) = record.fields.get("2").copied()
        {
            skipped.insert(format!("{layer}:{symbol}"));
            continue;
        }
        if record.kind == "ATTRIB" && matches!(record.fields.get("2"),Some(&("CDN_TYPE" | "PIN")))
        {
            continue;
        }
        if record.kind != "POLYLINE" || record.fields.get("70") != Some(&"1")
        {
            return Err(Error::Unsupported("Renesas 동박에서 닫힌 평면 POLYLINE 이외의 항목을 발견했습니다."));
        }
        let mut vertices = Vec::new();
        while records.peek().is_some_and(|record| record.kind == "VERTEX")
        {
            vertices.push(vertex(records.next().expect("확인한 DXF 정점이 필요합니다."))?);
        }
        if vertices.len() < 3 || records.next().is_none_or(|record| record.kind != "SEQEND")
        {
            return Err(Error::Geometry("Renesas 동박에 유효한 정점과 SEQEND가 필요합니다."));
        }
        let (outline,curve_count) = outline(&vertices)?;
        let shape = polygon(vec![outline]).filter(|shape| shape.is_valid() && shape.unsigned_area() > 0.0)
            .ok_or(Error::Geometry("Renesas 도체의 닫힌 경계가 단순 영역을 만들지 않습니다."))?;
        arcs += curve_count;
        copper.push(Copper {layer,side,label:layer,path:member,shape});
    }
    if copper.is_empty()
    {
        return Err(Error::Geometry("Renesas DXF의 확인된 동박을 찾지 못했습니다."));
    }
    let mut layers = loss("vendor_dxf_layers","패드·비아 블록, 마스크 및 풋프린트 표시 등 도체 경계 외 항목을 원문에 보존합니다.");
    layers["layers"] = json!(skipped);
    losses.push(layers);
    if arcs > 0
    {
        let mut curves = loss("vendor_dxf_curves","DXF 원호 경계를 최대 현 오차 0.002 mm의 직선 경계로 변환합니다.");
        curves["chord_error_mm"] = json!(CHORD_ERROR_MM);
        curves["source_arc_count"] = json!(arcs);
        losses.push(curves);
    }
    Ok(copper)
}

/// @brief AC1009 DXF의 실제 ENTITIES 구간에서 원래 코드·값 쌍을 읽는다.
fn entities(raw: &[u8]) -> Result<Vec<Entity<'_>>>
{
    let text = std::str::from_utf8(raw).ok().filter(|text| text.is_ascii())
        .ok_or(Error::Schema("Renesas DXF의 AC1009 ASCII 원문이 필요합니다."))?;
    let mut lines = text.lines().map(str::trim);
    let mut pairs = Vec::new();
    while let Some(key) = lines.next()
    {
        let value = lines.next().ok_or(Error::Resource("공급사 DXF 코드-값 쌍의 상한 또는 형식이 다릅니다."))?;
        if pairs.len() >= MAX_CODE_LINES/2
        {
            return Err(Error::Resource("공급사 DXF 코드-값 쌍의 상한 또는 형식이 다릅니다."));
        }
        pairs.push((key,value));
    }
    if !pairs.contains(&("1","AC1009"))
    {
        return Err(Error::Unsupported("Renesas DXF의 원래 AC1009 버전이 필요합니다."));
    }
    let start = pairs.iter().position(|pair| *pair == ("2","ENTITIES"))
        .ok_or(Error::Schema("Renesas DXF의 ENTITIES 구간이 필요합니다."))?;
    let mut records = Vec::new();
    for (key,value) in pairs.into_iter().skip(start+1)
    {
        match (key,value)
        {
            ("0","ENDSEC") => return Ok(records),
            ("0",kind) => records.push(Entity {kind,fields:BTreeMap::new()}),
            _ =>
            {
                if let Some(record) = records.last_mut()
                {
                    record.fields.insert(key,value);
                }
            }
        }
    }
    Err(Error::Schema("Renesas DXF의 ENTITIES 종료를 확인하십시오."))
}

fn vertex(record: &Entity<'_>) -> Result<Vertex>
{
    let value = |code| record.fields.get(code).copied();
    let point = point(value("10"),value("20"),1.0).ok_or(BAD_VERTEX)?;
    let optional = |code| number(Some(value(code).unwrap_or("0")),1.0).ok_or(BAD_VERTEX);
    if optional("30")? != 0.0 || optional("40")? != 0.0 || optional("41")? != 0.0
    {
        return Err(Error::Unsupported("Renesas 동박에 Z 좌표 또는 획 폭이 있습니다."));
    }
    Ok(Vertex {point,bulge:optional("42")?})
}

/// @brief 각 원호는 원래 양 끝점을 유지하고 현 오차가 주어진 범위에 들도록 분할한다.
fn outline(vertices: &[Vertex]) -> Result<(Vec<Point>,usize)>
{
    let mut output = Vec::new();
    let mut arcs = 0;
    for (vertex,next) in vertices.iter().zip(vertices.iter().cycle().skip(1))
    {
        let start = vertex.point;
        let end = next.point;
        if output.last() != Some(&start)
        {
            output.push(start);
        }
        let bulge = vertex.bulge;
        if bulge == 0.0 || start == end
        {
            continue;
        }
        let turn = 4.0*bulge.atan();
        let height = (1.0/bulge-bulge)/4.0;
        let center = [(start[0]+end[0])/2.0-(end[1]-start[1])*height,
            (start[1]+end[1])/2.0+(end[0]-start[0])*height];
        let radius = (start[0]-center[0]).hypot(start[1]-center[1]);
        let angle = (start[1]-center[1]).atan2(start[0]-center[0]);
        let increment = 2.0*(1.0-CHORD_ERROR_MM/radius).max(-1.0).acos();
        let count = (turn.abs()/increment).ceil();
        if !count.is_finite() || count > MAX_ARC_SEGMENTS
        {
            return Err(Error::Resource("공급사 원호가 변환 보간 상한을 초과했습니다."));
        }
        arcs += 1;
        for part in 1..count as usize
        {
            let current = angle+turn*part as f64/count;
            output.push([center[0]+radius*current.cos(),center[1]+radius*current.sin()]);
        }
    }
    if output.first() == output.last()
    {
        output.pop();
    }
    Ok((output,arcs))
}

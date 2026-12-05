//! @brief 발행한 DXF에서 실제 엔티티와 해석형 경계를 읽어 고정 도면과 대조한다.

mod clip;

use super::{Point, dxf, edges, rows};
use crate::{Error, Result};
use serde_json::{Value,json};

const EPSILON: f64 = 1e-6;
const MISMATCH: Error = Error::Integrity("저장한 DXF의 좌표, 구멍, 주석 또는 원본 연결이 종이 도면과 다릅니다.");
type Tag<'a> = (u16,&'a str);

pub(super) fn read_page(raw: &[u8], page: &Value) -> Result<Value>
{
    let text = std::str::from_utf8(raw).map_err(|_| Error::Integrity("도면 DXF는 UTF-8이어야 합니다."))?;
    let mut tags = Vec::new();
    let mut lines = text.lines();
    while let Some(code) = lines.next()
    {
        let code = code.trim().parse::<u16>().map_err(|_| MISMATCH)?;
        tags.push((code,lines.next().ok_or(MISMATCH)?));
    }
    let sections = tags.split(|(code,tag)| *code == 0 && *tag == "SECTION").skip(1).collect::<Vec<_>>();
    let section = |name| -> Result<&[Tag<'_>]> {
        let mut matches = sections.iter().filter(|section| section.first() == Some(&(2,name)));
        let tags = matches.next().ok_or(MISMATCH)?;
        need(matches.next().is_none())?;
        let end = tags.iter().position(|tag| *tag == (0,"ENDSEC")).ok_or(MISMATCH)?;
        Ok(&tags[1..end])
    };
    need(tags.last() == Some(&(0,"EOF")))?;
    let header = section("HEADER")?;
    let [x,y,w,h] = super::svg::box_mm(&page["view_box_mm"])?;
    for (key,expected) in [("$LIMMIN",[x,y]),("$LIMMAX",[x+w,y+h]),("$EXTMIN",[x,y]),("$EXTMAX",[x+w,y+h])]
    {
        let mut origin = Cursor::new(variable(header,key)?);
        need(same_point(origin.point(10)?,expected))?;
    }
    need(variable(header,"$ACADVER")? == [(1,dxf::VERSION)] && variable(header,"$INSUNITS")? == [(70,"4")]
        && variable(header,"$MEASUREMENT")? == [(70,"1")])?;
    let tables = section("TABLES")?;
    need(tables.windows(2).filter(|pair| pair[0] == (0,"TABLE")).all(|pair| pair[1].0 == 2))?;
    let viewport = tables.split(|(code,_)| *code == 0)
        .find(|record| record.contains(&(100,"AcDbViewportTableRecord")) && record.contains(&(2,"*Active"))).ok_or(MISMATCH)?;
    let field = |group| viewport.iter().find(|(code,_)| *code == group).ok_or(MISMATCH).and_then(|(_,value)| finite(value));
    need(close(field(40)?,h) && close(field(41)?,w/h) && same_point([field(12)?,field(22)?],[x+w/2.0,y+h/2.0]))?;
    let mut cursor = Cursor::new(section("ENTITIES")?);
    let primitives = rows(&page["primitives"])?;
    let mut clipped = if primitives.iter().any(|item| item.get("clip_rect_mm").is_some())
    {
        Some(clip::Clipped::read(tables,section("BLOCKS")?,section("OBJECTS")?)?)
    }
    else
    {
        None
    };
    let mut entity_count = 0;
    let mut arc_count = 0;
    for (index,item) in primitives.iter().enumerate()
    {
        let (parts,arcs) = if let Some(rectangle) = item.get("clip_rect_mm")
        {
            let (mut block,owner) = clipped.as_mut().ok_or(MISMATCH)?.geometry(&mut cursor,item,index,rectangle)?;
            let counts = primitive(&mut block,item,index,owner)?;
            need(block.tags.is_empty())?;
            counts
        }
        else
        {
            primitive(&mut cursor,item,index,dxf::MODEL)?
        };
        entity_count += parts;
        arc_count += arcs;
    }
    need(cursor.tags.is_empty() && clipped.as_ref().is_none_or(clip::Clipped::consumed))?;
    Ok(json!({"reader":"Rust DXF 그룹과 독립 bulge 산술","objects":primitives.len(),"entities":entity_count,
        "analytical_arcs":arc_count,"coordinate_tolerance_mm":EPSILON}))
}

fn primitive(cursor: &mut Cursor<'_>, item: &Value, index: usize, owner: &str) -> Result<(usize,usize)>
{
    let loops = if item["kind"] == "path" {rows(&item["loops"])?} else {&[]};
    let outlines = item["kind"] == "path" && item["fill"].is_null();
    let parts = if outlines {loops.len()} else {1};
    let mut arcs = 0;
    for part in 0..parts
    {
        let (kind,entity) = cursor.record()?;
        let xdata = entity.iter().position(|tag| *tag == (1001,dxf::APP)).ok_or(MISMATCH)?;
        let mut binding = Cursor::new(&entity[xdata+1..]);
        need(binding.take(1070)?.parse::<usize>().ok() == Some(index) && binding.take(1070)?.parse::<usize>().ok() == Some(part))?;
        for key in ["source_id","layer_id","net_id","role"]
        {
            need(binding.take(1000)? == item[key].as_str().unwrap_or_default())?;
        }
        need(binding.tags.is_empty())?;
        let mut geometry = Cursor::new(&entity[..xdata]);
        need(u32::from_str_radix(geometry.take(5)?,16).is_ok())?;
        geometry.literal(330,owner)?;
        geometry.literal(100,"AcDbEntity")?;
        need(geometry.take(8)? == dxf::layer(item) && geometry.take(420)?.parse::<u32>().ok() == Some(dxf::color(item)?))?;
        match (item["kind"].as_str(),kind)
        {
            (Some("path"),"LWPOLYLINE") if outlines => arcs += polyline(&mut geometry,&loops[part])?,
            (Some("path"),"HATCH") if !outlines => arcs += hatch(&mut geometry,loops)?,
            (Some("line"),"LINE") =>
            {
                geometry.literal(100,"AcDbLine")?;
                need(same_point(geometry.flat(10)?,edges::point(&item["start"])?)
                    && same_point(geometry.flat(11)?,edges::point(&item["end"])?))?;
            }
            (Some("text"),"TEXT") => annotation(&mut geometry,item)?,
            _ => return Err(MISMATCH),
        }
        need(geometry.tags.is_empty())?;
    }
    Ok((parts,arcs))
}

fn variable<'a>(tags: &'a [Tag<'a>], name: &str) -> Result<&'a [Tag<'a>]>
{
    let start = tags.iter().position(|tag| *tag == (9,name)).ok_or(MISMATCH)?+1;
    let group = &tags[start..];
    Ok(&group[..group.iter().position(|tag| tag.0 == 9).unwrap_or(group.len())])
}

fn annotation(input: &mut Cursor<'_>, item: &Value) -> Result<()>
{
    input.literal(100,"AcDbText")?;
    let insert = input.flat(10)?;
    need(close(input.number(40)?,edges::number(&item["height_mm"])?))?;
    need(input.take(1)? == item["text"].as_str().ok_or(MISMATCH)?)?;
    input.literal(7,dxf::APP)?;
    let align = dxf::alignment(item)?;
    need(input.take(72)?.parse::<u8>().ok() == Some(align))?;
    let second = input.flat(11)?;
    input.literal(100,"AcDbText")?;
    input.literal(73,"0")?;
    need(same_point(if align == 0 {insert} else {second},edges::point(&item["position"])?))
}

fn polyline(input: &mut Cursor<'_>, ring: &Value) -> Result<usize>
{
    input.literal(100,"AcDbPolyline")?;
    let count = input.count(90)?;
    input.literal(70,"1")?;
    let mut vertices = Vec::new();
    for _ in 0..count
    {
        vertices.push((input.point(10)?,input.number(42)?));
    }
    need(vertices.len() >= 2)?;
    compare_edges(ring,vertices.iter().zip(vertices.iter().cycle().skip(1)).map(|(&(start,bulge),&(end,_))| {
        if bulge == 0.0
        {
            return Ok(Edge::Line {start,end});
        }
        let [dx,dy] = [end[0]-start[0],end[1]-start[1]];
        need(dx != 0.0 || dy != 0.0)?;
        let shift = (1.0/bulge-bulge)/4.0;
        let center = [(start[0]+end[0])*0.5-dy*shift,(start[1]+end[1])*0.5+dx*shift];
        let radius = (start[0]-center[0]).hypot(start[1]-center[1]);
        let turn = (start[1]-center[1]).atan2(start[0]-center[0]).to_degrees();
        Ok(Edge::Arc {center,radius,start:turn,sweep:(4.0*bulge.atan()).to_degrees()})
    }))
}

fn hatch(input: &mut Cursor<'_>, loops: &[Value]) -> Result<usize>
{
    input.literal(100,"AcDbHatch")?;
    need(input.flat(10)? == [0.0,0.0])?;
    input.literal(2,"SOLID")?;
    input.literal(70,"1")?;
    input.literal(71,"0")?;
    need(input.count(91)? == loops.len())?;
    let mut arcs = 0;
    let expected = loops.iter().map(dxf::segments).collect::<Result<Vec<_>>>()?;
    for (flag,ring) in dxf::hatch_flags(&expected).zip(loops)
    {
        need(input.count(92)? == usize::from(flag))?;
        let count = input.count(93)?;
        let mut geometry = Vec::new();
        for _ in 0..count
        {
            geometry.push(match input.take(72)?
            {
                "1" => Edge::Line {start:input.point(10)?,end:input.point(11)?},
                "2" =>
                {
                    let center = input.point(10)?;
                    let radius = input.number(40)?;
                    let from = input.number(50)?;
                    let to = input.number(51)?;
                    let ccw = match input.take(73)? {"1" => true,"0" => false,_ => return Err(MISMATCH)};
                    let sweep = (to-from).rem_euclid(360.0);
                    Edge::Arc {center,radius,start:if ccw {from} else {360.0-from},sweep:if ccw {sweep} else {-sweep}}
                }
                _ => return Err(MISMATCH),
            });
        }
        arcs += compare_edges(ring,geometry.into_iter().map(Ok))?;
        input.literal(97,"0")?;
    }
    input.literal(75,"0")?;
    input.literal(76,"1")?;
    input.literal(98,"0")?;
    Ok(arcs)
}

enum Edge
{
    Line {start:Point,end:Point},
    Arc {center:Point,radius:f64,start:f64,sweep:f64},
}

/// @brief 실제로 읽은 선과 곡선을 원래 평면 경계와 대조한다.
fn compare_edges(ring: &Value, mut decoded: impl Iterator<Item=Result<Edge>>) -> Result<usize>
{
    let mut arcs = 0;
    for expected in rows(ring)?
    {
        match expected["kind"].as_str()
        {
            Some("line") =>
            {
                let Edge::Line {start,end} = decoded.next().ok_or(MISMATCH)?? else
                {
                    return Err(MISMATCH);
                };
                need(same_point(start,edges::point(&expected["start"])?) && same_point(end,edges::point(&expected["end"])?))?;
            }
            Some("arc") =>
            {
                let origin = edges::point(&expected["center"])?;
                let expected_radius = edges::number(&expected["radius"])?;
                let start_angle = edges::number(&expected["start_deg"])?;
                let turn = edges::number(&expected["sweep_deg"])?;
                let count = (turn.abs()/180.0).ceil() as usize;
                for part in 0..count
                {
                    let Edge::Arc {center,radius,start,sweep} = decoded.next().ok_or(MISMATCH)?? else
                    {
                        return Err(MISMATCH);
                    };
                    let angle = start_angle+part as f64*turn/count as f64;
                    let error = (angle-start+180.0).rem_euclid(360.0)-180.0;
                    need(same_point(center,origin) && close(radius,expected_radius)
                        && close(sweep,turn/count as f64) && close(error,0.0))?;
                    arcs += 1;
                }
            }
            _ => return Err(MISMATCH),
        }
    }
    need(decoded.next().is_none())?;
    Ok(arcs)
}

struct Cursor<'a>
{
    tags: &'a [Tag<'a>],
}

impl<'a> Cursor<'a>
{
    fn new(tags: &'a [Tag<'a>]) -> Self
    {
        Self {tags}
    }

    fn record(&mut self) -> Result<(&'a str,&'a [Tag<'a>])>
    {
        let kind = self.take(0)?;
        let end = self.tags.iter().position(|tag| tag.0 == 0).unwrap_or(self.tags.len());
        let (record,next) = self.tags.split_at(end);
        self.tags = next;
        Ok((kind,record))
    }

    fn take(&mut self, code: u16) -> Result<&'a str>
    {
        let (&(actual,value),rest) = self.tags.split_first().ok_or(MISMATCH)?;
        need(actual == code)?;
        self.tags = rest;
        Ok(value)
    }

    fn literal(&mut self, code: u16, expected: &str) -> Result<()>
    {
        need(self.take(code)? == expected)
    }

    fn number(&mut self, code: u16) -> Result<f64>
    {
        finite(self.take(code)?)
    }

    fn point(&mut self, group: u16) -> Result<Point>
    {
        Ok([self.number(group)?,self.number(group+10)?])
    }

    fn flat(&mut self, group: u16) -> Result<Point>
    {
        let point = self.point(group)?;
        need(self.number(group+20)? == 0.0)?;
        Ok(point)
    }

    fn count(&mut self, code: u16) -> Result<usize>
    {
        self.take(code)?.parse::<usize>().ok().filter(|count| *count <= self.tags.len()).ok_or(MISMATCH)
    }
}

fn finite(value: &str) -> Result<f64>
{
    value.parse::<f64>().ok().filter(|value| value.is_finite()).ok_or(MISMATCH)
}

fn need(condition: bool) -> Result<()>
{
    if !condition
    {
        return Err(MISMATCH);
    }
    Ok(())
}

fn close(left: f64, right: f64) -> bool
{
    (left-right).abs() <= EPSILON
}

fn same_point([x,y]: Point, [u,v]: Point) -> bool
{
    close(x,u) && close(y,v)
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief mm 단위와 한글 및 반대 방향의 실제 원호를 별도로 읽는다.
    #[test]
    fn dxf_keeps_units_text_and_signed_hatch_edges()
    {
        let page = json!({"view_box_mm":[0,0,297,210],"primitives":[
            {"kind":"path","fill":[35,48,64],"role":"geometry","layer_id":"층",
                "loops":[[{"kind":"arc","center":[80,40],"radius":5,"start_deg":30,"sweep_deg":360}],
                    [{"kind":"arc","center":[80,40],"radius":2,"start_deg":15,"sweep_deg":-360}]]},
            {"kind":"path","fill":null,"stroke":[35,48,64],"role":"geometry",
                "loops":[[{"kind":"arc","center":[50,40],"radius":10,"start_deg":45,"sweep_deg":360}]]},
            {"kind":"text","fill":[35,48,64],"role":"annotation","align":"right",
                "text":"한글 & <주석>","height_mm":2.5,"position":[20,30]}]});
        let raw = dxf::write_page(&page).unwrap();
        let report = read_page(&raw,&page).unwrap();
        assert_eq!(report["analytical_arcs"],6);
        assert_eq!(report["entities"],3);
        let text = String::from_utf8(raw).unwrap();
        let wrong_units = text.replacen("$INSUNITS\n70\n4","$INSUNITS\n70\n1",1);
        assert!(matches!(read_page(wrong_units.as_bytes(),&page),Err(Error::Integrity(_))));
        let wrong_annotation = text.replacen("한글 & <주석>","한글",1);
        assert!(matches!(read_page(wrong_annotation.as_bytes(),&page),Err(Error::Integrity(_))));
    }

    /// @brief 상세 블록의 실제 자르기가 꺼지거나 경계가 바뀌면 거절한다.
    #[test]
    fn dxf_checks_active_spatial_filter()
    {
        let page = json!({"view_box_mm":[0,0,297,210],"primitives":[
            {"kind":"path","fill":[35,48,64],"role":"geometry","clip_rect_mm":[43,31,8,7],
                "loops":[[{"kind":"arc","center":[42,35],"radius":4,"start_deg":0,"sweep_deg":360}]]}]});
        let raw = dxf::write_page(&page).unwrap();
        assert_eq!(read_page(&raw,&page).unwrap()["analytical_arcs"],2);
        let text = String::from_utf8(raw).unwrap();
        for (from,to) in [("\n71\n1\n72\n0\n73\n0\n","\n71\n0\n72\n0\n73\n0\n"),
            ("\n10\n43\n20\n31\n","\n10\n44\n20\n31\n")]
        {
            let changed = text.replacen(from,to,1);
            assert_ne!(changed,text);
            assert!(matches!(read_page(changed.as_bytes(),&page),Err(Error::Integrity(_))));
        }
    }
}

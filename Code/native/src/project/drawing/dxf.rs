//! @brief 기술 도면을 실제 mm 좌표와 원본 XDATA가 있는 UTF-8 DXF로 기록한다.

mod clip;

use super::{Point, edges, rows};
use super::edges::Edge as Segment;
use crate::{Error, Result};
use serde_json::Value;
use std::collections::BTreeSet;
use std::fmt::{Display, Write};

pub(super) const VERSION: &str = "AC1032";
pub(super) const APP: &str = "TRACEWAVE";
pub(super) const MODEL: &str = "1F";
const PAPER: &str = "20";

struct Writer
{
    body: String,
    next: u32,
}

impl Writer
{
    fn pair(&mut self, code: u16, value: impl Display)
    {
        writeln!(&mut self.body,"{code}\n{value}").expect("DXF 문자열 쓰기");
    }

    fn tag(&mut self, name: &str)
    {
        self.pair(0,name);
    }

    fn point(&mut self, code: u16, [x,y]: Point)
    {
        self.pair(code,x);
        self.pair(code+10,y);
    }

    fn flat_point(&mut self, code: u16, xy: Point)
    {
        self.point(code,xy);
        self.pair(code+20,0);
    }

    fn section(&mut self, name: &str)
    {
        self.tag("SECTION");
        self.pair(2,name);
    }

    fn variable(&mut self, name: &str, code: u16, value: impl Display)
    {
        self.pair(9,name);
        self.pair(code,value);
    }

    fn record(&mut self, kind: &str, handle: &str, owner: &str, class: &str)
    {
        self.tag(kind);
        self.pair(5,handle);
        self.pair(330,owner);
        self.pair(100,class);
    }

    fn table(&mut self, name: &str, count: usize) -> String
    {
        let handle = self.handle();
        self.tag("TABLE");
        self.pair(2,name);
        self.pair(5,&handle);
        self.pair(330,"0");
        self.pair(100,"AcDbSymbolTable");
        self.pair(70,count);
        handle
    }

    fn entry(&mut self, kind: &str, owner: &str, class: &str, name: &str)
    {
        let handle = self.handle();
        self.record(kind,&handle,owner,"AcDbSymbolTableRecord");
        self.pair(100,class);
        self.pair(2,name);
        self.pair(70,0);
    }

    fn handle(&mut self) -> String
    {
        let handle = format!("{:X}",self.next);
        self.next += 1;
        handle
    }

    fn setup(&mut self, view: [f64;4], primitives: &[Value], clips: &[clip::Clip]) -> Result<()>
    {
        let [x,y,w,h] = view;
        self.section("HEADER");
        self.variable("$ACADVER",1,VERSION);
        self.variable("$DWGCODEPAGE",3,"ANSI_1252");
        self.variable("$INSUNITS",70,4);
        self.variable("$MEASUREMENT",70,1);
        self.pair(9,"$EXTMIN");
        self.flat_point(10,[x,y]);
        self.pair(9,"$EXTMAX");
        self.flat_point(10,[x+w,y+h]);
        self.pair(9,"$LIMMIN");
        self.point(10,[x,y]);
        self.pair(9,"$LIMMAX");
        self.point(10,[x+w,y+h]);
        self.variable("$HANDSEED",5,"FFFFFF");
        self.tag("ENDSEC");

        self.section("TABLES");
        let owner = self.table("VPORT",1);
        self.entry("VPORT",&owner,"AcDbViewportTableRecord","*Active");
        self.point(10,[0.0,0.0]);
        self.point(11,[1.0,1.0]);
        self.point(12,[x+w/2.0,y+h/2.0]);
        self.flat_point(17,[0.0,0.0]);
        self.point(16,[0.0,0.0]);
        self.pair(36,1);
        self.pair(40,h);
        self.pair(41,w/h);
        self.tag("ENDTAB");

        let owner = self.table("LTYPE",3);
        for name in ["ByBlock","ByLayer","Continuous"]
        {
            self.entry("LTYPE",&owner,"AcDbLinetypeTableRecord",name);
            self.pair(3,"");
            self.pair(72,65);
            self.pair(73,0);
            self.pair(40,0);
        }
        self.tag("ENDTAB");

        let layers = std::iter::once("0".to_owned()).chain(primitives.iter().map(layer)).collect::<BTreeSet<_>>();
        let owner = self.table("LAYER",layers.len());
        for name in layers
        {
            self.entry("LAYER",&owner,"AcDbLayerTableRecord",&name);
            self.pair(62,7);
            self.pair(6,"Continuous");
        }
        self.tag("ENDTAB");

        let owner = self.table("STYLE",2);
        for (name,font) in [("Standard","txt"),(APP,"malgun.ttf")]
        {
            self.entry("STYLE",&owner,"AcDbTextStyleTableRecord",name);
            self.pair(40,0);
            self.pair(41,1);
            self.pair(50,0);
            self.pair(71,0);
            self.pair(42,2.5);
            self.pair(3,font);
            self.pair(4,"");
        }
        self.tag("ENDTAB");

        let owner = self.table("APPID",2);
        for name in ["ACAD",APP]
        {
            self.entry("APPID",&owner,"AcDbRegAppTableRecord",name);
        }
        self.tag("ENDTAB");
        let owner = self.table("BLOCK_RECORD",2+clips.len());
        let spaces = [("*Model_Space",MODEL),("*Paper_Space",PAPER)];
        for (name,handle) in spaces.into_iter().chain(clips.iter().map(|clip| (clip.name.as_str(),clip.block.as_str())))
        {
            self.record("BLOCK_RECORD",handle,&owner,"AcDbSymbolTableRecord");
            self.pair(100,"AcDbBlockTableRecord");
            self.pair(2,name);
            self.pair(70,0);
            self.pair(280,1);
            self.pair(281,0);
        }
        self.tag("ENDTAB");
        self.tag("ENDSEC");

        self.section("BLOCKS");
        for (name,handle) in spaces
        {
            self.block_start(name,handle);
            self.block_end(handle);
        }
        for clip in clips
        {
            self.block_start(&clip.name,&clip.block);
            self.primitive(&primitives[clip.index],clip.index,&clip.block)?;
            self.block_end(&clip.block);
        }
        self.tag("ENDSEC");
        Ok(())
    }

    fn block_start(&mut self, name: &str, owner: &str)
    {
        let block = self.handle();
        self.record("BLOCK",&block,owner,"AcDbEntity");
        self.pair(8,"0");
        self.pair(100,"AcDbBlockBegin");
        self.pair(2,name);
        self.pair(70,0);
        self.flat_point(10,[0.0,0.0]);
        self.pair(3,name);
        self.pair(1,"");
    }

    fn block_end(&mut self, owner: &str)
    {
        let handle = self.handle();
        self.record("ENDBLK",&handle,owner,"AcDbEntity");
        self.pair(8,"0");
        self.pair(100,"AcDbBlockEnd");
    }

    fn entity(&mut self, item: &Value, kind: &str, class: &str, owner: &str) -> Result<()>
    {
        let handle = self.handle();
        self.record(kind,&handle,owner,"AcDbEntity");
        self.pair(8,layer(item));
        self.pair(420,color(item)?);
        self.pair(100,class);
        Ok(())
    }

    fn bind(&mut self, item: &Value, index: usize, part: usize) -> Result<()>
    {
        self.pair(1001,APP);
        self.pair(1070,i16::try_from(index).map_err(|_| Error::Resource("DXF 원본 순번의 상한을 초과했습니다."))?);
        self.pair(1070,i16::try_from(part).map_err(|_| Error::Resource("DXF 원본 경계 순번의 상한을 초과했습니다."))?);
        for key in ["source_id","layer_id","net_id","role"]
        {
            self.pair(1000,valid_text(item[key].as_str().unwrap_or_default(),255)?);
        }
        Ok(())
    }

    fn hatch(&mut self, item: &Value, loops: &[Vec<Segment>], owner: &str) -> Result<()>
    {
        self.entity(item,"HATCH","AcDbHatch",owner)?;
        self.flat_point(10,[0.0,0.0]);
        self.pair(2,"SOLID");
        self.pair(70,1);
        self.pair(71,0);
        self.pair(91,loops.len());
        for (flag,edges) in hatch_flags(loops).zip(loops)
        {
            self.pair(92,flag);
            self.pair(93,edges.len());
            for edge in edges
            {
                match *edge
                {
                    Segment::Line {start,end} =>
                    {
                        self.pair(72,1);
                        self.point(10,start);
                        self.point(11,end);
                    }
                    Segment::Arc {center,radius,start,sweep} =>
                    {
                        self.pair(72,2);
                        self.point(10,center);
                        self.pair(40,radius);
                        let (from,to) = if sweep > 0.0 {(start,start+sweep)} else {(start+sweep,start)};
                        let [mut from,mut to] = [from,to];
                        if sweep < 0.0
                        {
                            [from,to] = [360.0-to,360.0-from];
                        }
                        self.pair(50,from.rem_euclid(360.0));
                        self.pair(51,to.rem_euclid(360.0));
                        self.pair(73,u8::from(sweep > 0.0));
                    }
                }
            }
            self.pair(97,0);
        }
        self.pair(75,0);
        self.pair(76,1);
        self.pair(98,0);
        Ok(())
    }

    fn polyline(&mut self, item: &Value, edges: &[Segment], owner: &str) -> Result<()>
    {
        self.entity(item,"LWPOLYLINE","AcDbPolyline",owner)?;
        self.pair(90,edges.len());
        self.pair(70,1);
        for edge in edges
        {
            let (point,bulge) = match *edge
            {
                Segment::Line {start,..} => (start,0.0),
                Segment::Arc {center,radius,start,sweep} =>
                {
                    let (sin,cos) = start.to_radians().sin_cos();
                    ([center[0]+radius*cos,center[1]+radius*sin],(sweep.to_radians()/4.0).tan())
                }
            };
            self.point(10,point);
            self.pair(42,bulge);
        }
        Ok(())
    }

    fn primitive(&mut self, item: &Value, index: usize, owner: &str) -> Result<()>
    {
        match item["kind"].as_str()
        {
            Some("path") =>
            {
                let loops = rows(&item["loops"])?.iter().map(segments).collect::<Result<Vec<_>>>()?;
                if item["fill"].is_null()
                {
                    for (part,ring) in loops.iter().enumerate()
                    {
                        self.polyline(item,ring,owner)?;
                        self.bind(item,index,part)?;
                    }
                    return Ok(());
                }
                self.hatch(item,&loops,owner)?;
            }
            Some("line") =>
            {
                self.entity(item,"LINE","AcDbLine",owner)?;
                self.flat_point(10,edges::point(&item["start"])?);
                self.flat_point(11,edges::point(&item["end"])?);
            }
            Some("text") =>
            {
                self.entity(item,"TEXT","AcDbText",owner)?;
                let position = edges::point(&item["position"])?;
                self.flat_point(10,position);
                self.pair(40,edges::number(&item["height_mm"])?);
                let text = item["text"].as_str().ok_or(Error::Integrity("DXF의 원래 주석이 없습니다."))?;
                self.pair(1,valid_text(text,2049)?);
                self.pair(7,APP);
                self.pair(72,alignment(item)?);
                self.flat_point(11,position);
                self.pair(100,"AcDbText");
                self.pair(73,0);
            }
            _ => return Err(Error::Unsupported("DXF에서 지원하지 않는 기술 도면 항목입니다.")),
        }
        self.bind(item,index,0)
    }
}

pub(super) fn write_page(page: &Value) -> Result<Vec<u8>>
{
    let view = super::svg::box_mm(&page["view_box_mm"])?;
    let primitives = rows(&page["primitives"])?;
    let mut writer = Writer {body:String::new(),next:256};
    let clips = primitives.iter().enumerate().filter_map(|(index,item)| Some((index,item.get("clip_rect_mm")?)))
        .map(|(index,rectangle)| clip::Clip::new(&mut writer,index,rectangle)).collect::<Result<Vec<_>>>()?;
    writer.setup(view,primitives,&clips)?;
    writer.section("ENTITIES");
    let mut clipped = clips.iter().peekable();
    for (index,item) in primitives.iter().enumerate()
    {
        if let Some(clip) = clipped.next_if(|clip| clip.index == index)
        {
            clip.insert(&mut writer,item)?;
        }
        else
        {
            writer.primitive(item,index,MODEL)?;
        }
    }
    writer.tag("ENDSEC");
    if !clips.is_empty()
    {
        clip::objects(&mut writer,&clips);
    }
    writer.tag("EOF");
    Ok(writer.body.into_bytes())
}

pub(super) fn segments(value: &Value) -> Result<Vec<Segment>>
{
    let mut edges = Vec::new();
    for edge in rows(value)?
    {
        match edge["kind"].as_str()
        {
            Some("line") => edges.push(Segment::Line {start:edges::point(&edge["start"])?,end:edges::point(&edge["end"])?}),
            Some("arc") =>
            {
                let center = edges::point(&edge["center"])?;
                let radius = edges::number(&edge["radius"])?;
                let start = edges::number(&edge["start_deg"])?;
                let sweep = edges::number(&edge["sweep_deg"])?;
                if radius <= 0.0 || sweep == 0.0 || sweep.abs() > 360.0
                {
                    return Err(Error::Geometry("DXF 원호의 반지름 또는 방향이 유효 범위를 벗어났습니다."));
                }
                let count = if sweep.abs() > 180.0 {2} else {1};
                let turn = sweep/count as f64;
                for step in 0..count
                {
                    edges.push(Segment::Arc {center,radius,start:start+turn*step as f64,sweep:turn});
                }
            }
            _ => return Err(Error::Geometry("DXF 경계는 해석형 선과 원호를 사용합니다.")),
        }
    }
    if edges.len() < 2
    {
        return Err(Error::Geometry("DXF 폐곡선의 경계가 부족합니다."));
    }
    Ok(edges)
}

/// @brief 서로 분리된 재료의 외곽을 안쪽 해치 경계와 구분한다.
pub(super) fn hatch_flags(loops: &[Vec<Segment>]) -> impl Iterator<Item=u8> + '_
{
    loops.iter().enumerate().map(|(index,ring)| {
        let point = match ring[0]
        {
            Segment::Line {start,..} => start,
            Segment::Arc {center,radius,start,..} => edges::polar(center,radius,start),
        };
        if loops.iter().enumerate().any(|(other,ring)| index != other && edges::inside(ring,point))
        {
            16
        }
        else
        {
            1
        }
    })
}

pub(super) fn alignment(item: &Value) -> Result<u8>
{
    match item["align"].as_str()
    {
        Some("left") => Ok(0),
        Some("center") => Ok(1),
        Some("right") => Ok(2),
        _ => Err(Error::Integrity("DXF 주석의 정렬이 유효하지 않습니다.")),
    }
}

pub(super) fn layer(item: &Value) -> String
{
    if let Some(id) = item["layer_id"].as_str()
    {
        return format!("G_{id}");
    }
    if item["role"] == "geometry" {"BOARD".to_owned()} else {"ANNOTATION".to_owned()}
}

pub(super) fn color(item: &Value) -> Result<u32>
{
    let source = if item["fill"].is_null() {&item["stroke"]} else {&item["fill"]};
    let channels = rows(source)?;
    if channels.len() != 3
    {
        return Err(Error::Integrity("DXF 색에는 RGB 채널 세 개가 필요합니다."));
    }
    channels.iter().try_fold(0,|packed,value| {
        let byte = value.as_u64().and_then(|number| u8::try_from(number).ok())
            .ok_or(Error::Integrity("DXF RGB 채널이 색 범위를 벗어났습니다."))?;
        Ok((packed<<8)|u32::from(byte))
    })
}

fn valid_text(text: &str, max: usize) -> Result<&str>
{
    if text.len() > max || text.chars().any(|character| character.is_ascii_control())
    {
        return Err(Error::Unsupported("DXF 한 줄 문자열의 길이 또는 제어 문자가 허용 범위를 벗어났습니다."));
    }
    Ok(text)
}

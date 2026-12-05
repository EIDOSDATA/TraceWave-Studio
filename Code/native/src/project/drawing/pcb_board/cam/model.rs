//! @brief 봉인 PCB를 Gerber/XNC의 공통 mm 좌표와 Job의 원본 역할로 평가한다.

use super::super::{Board, Edge, aperture, boundary, edges, id, known, quantity, records, via};
use crate::{Error, Result};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub(super) const UNITS: f64 = 1_000_000.0;
pub(super) const QUANTUM_MM: f64 = 1e-6;
pub(super) const FILE_LIMIT: usize = 16 * 1024 * 1024;
pub(super) const COMMAND_LIMIT: usize = 250_000;

type Point = [f64;2];
pub(super) type Grid = [i64;2];

#[derive(Debug,PartialEq)]
pub(super) struct Plot
{
    pub function: String,
    pub polarity: String,
    pub project: String,
    pub objects: Vec<Object>,
}

#[derive(Debug,PartialEq)]
pub(super) struct Object
{
    pub id: String,
    pub net: Option<String>,
    pub shape: Shape,
}

#[derive(Debug,PartialEq)]
pub(super) enum Shape
{
    Stroke {width:i64, path:Path},
    Flash {center:Grid, aperture:Aperture},
    Region(Vec<Path>),
    Outline(Vec<Path>),
}

#[derive(Debug,PartialEq)]
pub(super) enum Aperture
{
    Circle(i64),
    Rectangle([i64;2]),
}

#[derive(Debug,PartialEq)]
pub(super) struct Path
{
    pub start: Grid,
    pub segments: Vec<Segment>,
}

#[derive(Debug,PartialEq)]
pub(super) enum Segment
{
    Line(Grid),
    Arc {end:Grid, offset:Grid, counterclockwise:bool},
}

#[derive(Debug,PartialEq)]
pub(super) struct DrillSet
{
    pub function: String,
    pub objects: Vec<Drill>,
}

#[derive(Debug,PartialEq)]
pub(super) struct Drill
{
    pub id: String,
    pub width: i64,
    pub shape: DrillShape,
}

#[derive(Debug,PartialEq)]
pub(super) enum DrillShape
{
    Circle(Grid),
    Slot {start:Grid, end:Grid},
}

pub(super) struct Model
{
    pub plots: Vec<(String,Plot)>,
    pub drills: Vec<(&'static str,DrillSet)>,
    pub job: Value,
}

impl Model
{
    /// @brief 동일 스냅샷의 실제 도체와 가공, 적층에서 전체 패키지의 닫힌 파일 목록을 만든다.
    pub(super) fn read(board: &Board<'_>, order: &[Value]) -> Result<Self>
    {
        let doc = board.document;
        let geometry = records(&doc["geometry"]);
        let shapes = records(&board.scene["shapes"]);
        let vias = via::read(doc,geometry,shapes,&board.outline)?;
        let machining = board.machining(&BTreeSet::new())?;
        let layers = records(&doc["stackup"]);
        let artwork = records(&doc["pcb"]["artwork_layers"]);
        let project = doc["project_id"].as_str().ok_or(Error::Integrity("CAM 공통 원점의 프로젝트 식별자가 없습니다."))?;
        let mut files = Vec::new();
        let mut attributes = Vec::new();
        for identity in order
        {
            let source = layers.iter().chain(artwork).find(|row| row["id"] == *identity)
                .ok_or(Error::Reference("CAM의 원래 제조층을 찾을 수 없습니다."))?;
            let (function,polarity) = layer_function(board,source)?;
            let mut objects = Vec::new();
            if source["role"] == "conductor"
            {
                for row in geometry.iter().filter(|row| row["include_in_export"] == true)
                {
                    if row["kind"] == "via"
                    {
                        if let Some(via) = vias.iter().find(|via| via.source["id"] == row["id"] && via.crosses(source))
                        {
                            let loops = via.loops().into_iter().map(<[Edge]>::to_vec).collect::<Vec<_>>();
                            objects.push(object(doc,row,&row["net_id"],Shape::Region(contours(&loops)?))?);
                        }
                        continue;
                    }
                    if row["layer_id"] != source["id"]
                    {
                        continue;
                    }
                    let shape = shapes.iter().find(|shape| shape["id"] == row["id"])
                        .ok_or(Error::Integrity("고정 CAM 원본의 도체 형상이 없습니다."))?;
                    let original = edges::shape(shape)?;
                    let actual = machining.copper(shape,source,&vias)?;
                    let native = if same_loops(&actual,&original)
                    {
                        native_shape(shape)?
                    }
                    else
                    {
                        None
                    };
                    let plotted = match native
                    {
                        Some(native) => native,
                        None => Shape::Region(contours(&actual)?),
                    };
                    objects.push(object(doc,row,&row["net_id"],plotted)?);
                }
                for (hole,loops) in &machining.shells
                {
                    objects.push(object(doc,hole,&hole["plating"]["net_id"],Shape::Region(contours(loops)?))?);
                }
            }
            else
            {
                for row in records(&doc["pcb"]["apertures"]).iter().filter(|row| row["artwork_layer_id"] == source["id"])
                {
                    let opening = boundary(&aperture(doc,row)?,0.0)?;
                    objects.push(object(doc,row,&Value::Null,Shape::Region(contours(&opening)?))?);
                }
            }
            let name = board.targets.get(id(source)?).ok_or(Error::Reference("CAM 대상 파일명이 없습니다."))?.clone();
            attributes.push(json!({"Path":name,"FileFunction":function,"FilePolarity":polarity}));
            files.push((name,Plot {function,polarity,project:project.to_owned(),objects}));
        }
        let mut objects = vec![outline(id(&doc["board"])?,std::slice::from_ref(&board.outline))?];
        for row in &board.cutouts
        {
            objects.push(outline(id(row)?,&boundary(&row["shape"],0.0)?)?);
        }
        let function = "Profile,NP".to_owned();
        let polarity = "Positive".to_owned();
        attributes.push(json!({"Path":"outline.gbr","FileFunction":function,"FilePolarity":polarity}));
        files.push(("outline.gbr".to_owned(),Plot {function,polarity,project:project.to_owned(),objects}));
        let drills = drills(board,&vias)?;
        for (name,drills) in &drills
        {
            attributes.push(json!({"Path":name,"FileFunction":drills.function,"FilePolarity":"Positive"}));
        }
        let (stack,thickness) = stackup(doc,layers)?;
        let [x,y,right,top] = board.bounds;
        let job = json!({"Header":{"GenerationSoftware":{"Vendor":"TraceWave","Application":"Studio","Version":"0.1"},
                "Comment":"Source values and unknowns are preserved in sidecar.json; no manufacturing qualification."},
            "GeneralSpecs":{"LayerNumber":board.conductors.len(),"BoardThickness":thickness,"Size":{"X":right-x,"Y":top-y}},
            "MaterialStackup":stack,"FilesAttributes":attributes});
        Ok(Self {plots:files,drills,job})
    }
}

fn layer_function(board: &Board<'_>, source: &Value) -> Result<(String,String)>
{
    if source["role"] == "conductor"
    {
        let index = board.conductors.iter().rev().position(|row| row["id"] == source["id"])
            .ok_or(Error::Reference("CAM 도체의 실제 적층 순서가 없습니다."))?;
        let side = if index == 0 {"Top"} else if index+1 == board.conductors.len() {"Bot"} else {"Inr"};
        return Ok((format!("Copper,L{},{side}",index+1),"Positive".to_owned()));
    }
    let side = if source["side"] == "top" {"Top"} else {"Bot"};
    let (role,polarity) = match source["role"].as_str()
    {
        Some("solder_mask") => ("Soldermask","Negative"),
        Some("solder_paste") => ("Paste","Positive"),
        _ => return Err(Error::Unsupported("지원하지 않는 CAM 제조층 역할입니다.")),
    };
    Ok((format!("{role},{side}"),polarity.to_owned()))
}

fn object(document: &Value, row: &Value, net: &Value, shape: Shape) -> Result<Object>
{
    let name = match net.as_str()
    {
        Some(net) => records(&document["nets"]).iter().find(|row| row["id"] == net).and_then(|row| row["name"].as_str())
            .ok_or(Error::Connectivity("Gerber에 명시할 실제 net 이름이 없습니다."))?,
        None => "",
    };
    Ok(Object {id:id(row)?.to_owned(),net:Some(name.to_owned()),shape})
}

fn outline(identity: &str, loops: &[Vec<Edge>]) -> Result<Object>
{
    Ok(Object {id:identity.to_owned(),net:None,shape:Shape::Outline(contours(loops)?)})
}

/// @brief 절삭하지 않은 객체만 실제 draw, arc 또는 flash로 보존한다.
fn native_shape(shape: &Value) -> Result<Option<Shape>>
{
    let path = match shape["kind"].as_str()
    {
        Some("line_path") =>
        {
            Path {start:grid(edges::point(&shape["start"])?)?,
                segments:vec![Segment::Line(grid(edges::point(&shape["end"])?)?)]}
        }
        Some("arc_path") =>
        {
            let center = edges::point(&shape["center"])?;
            let radius = known(&shape["radius"])?;
            let start_angle = known(&shape["start_angle"])?;
            let sweep = known(&shape["sweep_angle"])?;
            let start = grid(edges::polar(center,radius,start_angle))?;
            let end = if sweep.abs() == 360.0 {start} else {grid(edges::polar(center,radius,start_angle+sweep))?};
            Path {start,segments:vec![arc(start,end,grid(center)?,sweep > 0.0)]}
        }
        Some("pad") =>
        {
            let [width,height] = edges::point(&shape["size"])?;
            let aperture = if shape["pad_shape"] == "circle"
            {
                Aperture::Circle(positive_grid(width)?)
            }
            else if known(&shape["rotation"])?.rem_euclid(180.0).abs() < 1e-10
            {
                Aperture::Rectangle([positive_grid(width)?,positive_grid(height)?])
            }
            else
            {
                return Ok(None);
            };
            return Ok(Some(Shape::Flash {aperture,center:grid(edges::point(&shape["center"])?)?}));
        }
        _ => return Ok(None),
    };
    Ok(Some(Shape::Stroke {width:positive_grid(known(&shape["width"])?)?,path}))
}

fn same_loops(left: &[Vec<Edge>], right: &[Vec<Edge>]) -> bool
{
    left.len() == right.len() && left.iter().zip(right).all(|(a,b)| a.len() == b.len()
        && a == b)
}

/// @brief 폐곡선의 해석형 변과 원호를 유지하고 완전한 원을 두 원호로 기록한다.
fn contours(loops: &[Vec<Edge>]) -> Result<Vec<Path>>
{
    loops.iter().map(|edges| {
        let start = grid(edge_start(*edges.first().ok_or(Error::Geometry("CAM 경계에 닫힌 원래 변이 필요합니다."))?))?;
        let mut cursor = start;
        let mut segments = Vec::new();
        for (index,&edge) in edges.iter().enumerate()
        {
            if !near(cursor,grid(edge_start(edge))?)
            {
                return Err(Error::Geometry("CAM 원래 경계의 접합점이 연결되지 않습니다."));
            }
            let last = index+1 == edges.len();
            match edge
            {
                Edge::Line {end,..} =>
                {
                    let next = checked_end(grid(end)?,start,last)?;
                    if cursor != next
                    {
                        segments.push(Segment::Line(next));
                    }
                    cursor = next;
                }
                Edge::Arc {center,radius,start:angle,sweep} =>
                {
                    let middle = sweep.abs() >= 359.999999;
                    let count = if middle {2} else {1};
                    let center_nm = grid(center)?;
                    for step in 1..=count
                    {
                        let end = grid(edges::polar(center,radius,angle+sweep*f64::from(step)/f64::from(count)))?;
                        let end = checked_end(end,start,last && step == count)?;
                        segments.push(arc(cursor,end,center_nm,sweep > 0.0));
                        cursor = end;
                    }
                }
            }
        }
        if segments.is_empty()
        {
            return Err(Error::Geometry("CAM 좌표 격자에 닫힌 경계를 표현할 수 없습니다."));
        }
        Ok(Path {start,segments})
    }).collect()
}

fn edge_start(edge: Edge) -> Point
{
    match edge
    {
        Edge::Line {start,..} => start,
        Edge::Arc {center,radius,start,..} => edges::polar(center,radius,start),
    }
}

pub(super) fn segment_end(value: &Segment) -> Grid
{
    match *value
    {
        Segment::Line(end) | Segment::Arc {end,..} => end,
    }
}

fn checked_end(value: Grid, start: Grid, last: bool) -> Result<Grid>
{
    if !last
    {
        return Ok(value);
    }
    if !near(value,start)
    {
        return Err(Error::Geometry("CAM에 닫히지 않은 제조 경계가 있습니다."));
    }
    Ok(start)
}

fn near(a: Grid, b: Grid) -> bool
{
    a[0].abs_diff(b[0]) <= 1 && a[1].abs_diff(b[1]) <= 1
}

fn arc(from: Grid, end: Grid, center: Grid, counterclockwise: bool) -> Segment
{
    Segment::Arc {end,offset:[center[0]-from[0],center[1]-from[1]],counterclockwise}
}

fn drills(board: &Board<'_>, vias: &[via::Via<'_>]) -> Result<Vec<(&'static str,DrillSet)>>
{
    let mut plated = Vec::new();
    let mut nonplated = Vec::new();
    for row in &board.holes
    {
        let shape = &row["shape"];
        let center = edges::point(&shape["center_mm"])?;
        let (drill,width) = if shape["kind"] == "capsule"
        {
            let width = known(&shape["finished_width_mm"])?;
            let length = known(&shape["finished_length_mm"])?;
            let theta = known(&shape["rotation_deg"])?;
            let half = (length-width)/2.0;
            let start = grid(edges::polar(center,half,theta+180.0))?;
            let end = grid(edges::polar(center,half,theta))?;
            (DrillShape::Slot {start,end},width)
        }
        else
        {
            (DrillShape::Circle(grid(center)?),known(&shape["diameter_mm"])?)
        };
        let output = if row["plating"]["state"] == "plated" {&mut plated} else {&mut nonplated};
        output.push(Drill {id:id(row)?.to_owned(),width:positive_grid(width)?,shape:drill});
    }
    for via in vias
    {
        if !board.conductors.iter().all(|layer| via.crosses(layer))
        {
            return Err(Error::Unsupported("물리 비아의 부분 관통 범위에는 별도의 XNC 층별 드릴 파일이 필요합니다."));
        }
        let center = grid(edges::point(&via.shape["center"])?)?;
        let width = positive_grid(known(&via.shape["finished_hole_diameter"])?)?;
        plated.push(Drill {id:id(via.source)?.to_owned(),width,shape:DrillShape::Circle(center)});
    }
    if board.conductors.is_empty() && (!plated.is_empty() || !nonplated.is_empty())
    {
        return Err(Error::Geometry("XNC 관통 범위를 기록할 명시 도체층이 필요합니다."));
    }
    let mut result = Vec::new();
    for (name,role,kind,objects) in [("plated.xnc","Plated","PTH",plated),("nonplated.xnc","NonPlated","NPTH",nonplated)]
    {
        if !objects.is_empty()
        {
            let function = format!("{role},1,{},{kind}",board.conductors.len());
            result.push((name,DrillSet {function,objects}));
        }
    }
    Ok(result)
}

/// @brief 재료가 연속한 실제 높이와 알려진 물성만 제조 Job의 적층으로 보존한다.
fn stackup(document: &Value, layers: &[Value]) -> Result<(Vec<Value>,f64)>
{
    let mut stack = Vec::new();
    let mut previous_bottom = None::<f64>;
    let mut top = None;
    for layer in layers.iter().rev()
    {
        let z = known(&quantity(document,&layer["z_min"],"length","mm")?)?;
        let thickness = known(&quantity(document,&layer["thickness"],"length","mm")?)?;
        if previous_bottom.is_some_and(|bottom| (bottom-z-thickness).abs() > QUANTUM_MM)
        {
            return Err(Error::Unsupported("CAM 발행에는 간격을 임의로 채우지 않는 명시 연속 적층이 필요합니다."));
        }
        previous_bottom = Some(z);
        top.get_or_insert(z+thickness);
        let kind = if layer["role"] == "conductor" {"Copper"} else {"Dielectric"};
        let mut row = json!({"Type":kind,"Name":layer["name"],"Thickness":thickness});
        if let Some(material) = records(&document["materials"]).iter().find(|row| row["id"] == layer["material_id"])
        {
            row["Material"] = material["name"].clone();
            for (key,dimension,unit,label) in [("epsilon_r","dimensionless","1","DielectricConstant"),
                ("tan_delta","dimensionless","1","LossTangent"),("conductivity","conductivity","S/m","Conductivity")]
            {
                let amount = quantity(document,&material[key],dimension,unit)?;
                if !amount.is_null()
                {
                    row[label] = amount;
                }
            }
        }
        stack.push(row);
    }
    let thickness = top.zip(previous_bottom).map(|(top,bottom)| top-bottom)
        .ok_or(Error::Geometry("CAM Job의 기판 두께가 미정입니다."))?;
    Ok((stack,thickness))
}

fn grid([x,y]: Point) -> Result<Grid>
{
    Ok([number(x)?,number(y)?])
}

fn positive_grid(value: f64) -> Result<i64>
{
    let result = number(value)?;
    if result <= 0
    {
        return Err(Error::Geometry("CAM 양자화 후의 실제 폭 또는 완성 지름은 양수여야 합니다."));
    }
    Ok(result)
}

fn number(value: f64) -> Result<i64>
{
    if !value.is_finite() || (value*UNITS).round_ties_even().abs() >= 1e6*UNITS
    {
        return Err(Error::Resource("CAM 6.6 mm 수치가 지원 범위를 벗어났습니다."));
    }
    Ok((value*UNITS).round_ties_even() as i64)
}

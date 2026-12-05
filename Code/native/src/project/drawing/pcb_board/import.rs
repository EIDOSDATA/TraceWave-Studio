//! @brief 네이티브 KiCad 수입에서 편집 가능한 객체, 원래 제조 단서와 손실을 읽는다.

use super::sexpr::{self, Node};
use super::{BOARD_FORMAT, FOOTPRINT_FORMAT};
use crate::canonical::sha256;
use crate::{Error, Result, canonical_hash};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, VecDeque};

type Point = [f64; 2];

const ZONE_LOSS: &str = "명시 planar_region은 KiCad 자동 zone 재채움/연결/섬 정책을 계승하지 않습니다. 원문 정책과 cache는 파일에 보존됩니다.";
const IGNORED: &[&str] = &["version","generator","generator_version","general","paper","title_block","layers","setup",
    "net","property","at","layer","uuid","tstamp","attr","descr","tags","path","sheetname","sheetfile","tedit",
    "embedded_fonts","locked","autoplace_cost90","autoplace_cost180","solder_mask_margin","solder_paste_margin",
    "solder_paste_ratio","clearance","zone_connect","thermal_width","thermal_gap"];

#[derive(Clone, Copy, Default, Serialize)]
struct Placement
{
    origin_mm: Point,
    rotation_deg: f64,
    side: &'static str,
}

impl Placement
{
    fn world(self, [x,y]: Point) -> Point
    {
        let (sin,cos) = self.rotation_deg.to_radians().sin_cos();
        [self.origin_mm[0]+x*cos-y*sin,self.origin_mm[1]+x*sin+y*cos]
    }
}

#[derive(Default, Serialize)]
struct Objects
{
    shapes: Vec<Value>,
    edges: Vec<Value>,
    footprints: Vec<Value>,
    keepouts: Vec<Value>,
    artwork: Vec<Value>,
    losses: Vec<Value>,
}

struct Nets<'a>
{
    order: Vec<u32>,
    names: BTreeMap<u32, Option<&'a str>>,
    codes: BTreeMap<&'a str, u32>,
}

impl<'a> Nets<'a>
{
    /// @brief 옛 정수 코드와 KiCad 10 이름을 원문 순서에 묶는다.
    fn read(root: &'a [Node]) -> Result<Self>
    {
        let mut result = Self {order:vec![0],names:BTreeMap::from([(0,None)]),codes:BTreeMap::new()};
        for net in children(root,"net")
        {
            if net.len() < 3 || matches!(net.get(1),Some(Node::Quoted(_)))
            {
                continue;
            }
            let code = integer(net,1)?;
            let name = atom(net,2)?;
            let previous = result.names.insert(code,(!name.is_empty()).then_some(name));
            if code != 0
            {
                if previous.is_some()
                {
                    return Err(Error::Schema("KiCad net 코드가 중복됩니다."));
                }
                result.order.push(code);
            }
        }
        for code in &result.order
        {
            if let Some(name) = result.names[code]
            {
                result.codes.entry(name).or_insert(*code);
            }
        }
        let mut next = result.names.last_key_value().map_or(1, |(code,_)| code+1);
        let mut pending = vec![root];
        while let Some(node) = pending.pop()
        {
            if let [Node::Symbol(kind),Node::Quoted(name)] = node
            {
                if kind == "net" && !name.is_empty() && !result.codes.contains_key(name.as_str())
                {
                    result.names.insert(next,Some(name));
                    result.codes.insert(name,next);
                    result.order.push(next);
                    next += 1;
                }
            }
            pending.extend(subexpressions(node));
        }
        Ok(result)
    }

    fn reference(&self, source: Option<&[Node]>) -> Result<(u32,Option<&'a str>)>
    {
        let code = match source
        {
            Some(node) if matches!(node.get(1),Some(Node::Quoted(_))) =>
            {
                let name = atom(node,1)?;
                if name.is_empty()
                {
                    0
                }
                else
                {
                    self.codes.get(name).copied().filter(|code| *code != 0)
                        .ok_or(Error::Connectivity("KiCad 10 net 이름이 등록되지 않았습니다."))?
                }
            }
            Some(node) => integer(node,1)?,
            None => 0,
        };
        let name = self.names.get(&code).ok_or(Error::Connectivity("KiCad 객체의 net 코드가 정의되지 않았습니다."))?;
        Ok((code,*name))
    }
}

/// @brief 고정 parser 코드의 실제 소스 해시를 보고서의 엔진 식별에 쓴다.
pub(in crate::project) fn reader_identity() -> Result<Value>
{
    let source = json!({"reader":sha256(include_bytes!("import.rs")),"grammar":sha256(include_bytes!("sexpr.rs"))});
    Ok(json!({"profile_id":"rfad.native-kicad-parser/0.1","engine":"rust","entry_sha256":source["reader"],
        "source_sha256":canonical_hash(&source)?}))
}

/// @brief 형식에 맞는 단일 KiCad 원문을 보존 보고서로 해석한다.
pub(in crate::project) fn read_package(format: &str, name: &str, raw: &[u8]) -> Result<Value>
{
    let (expected,suffix) = match format
    {
        BOARD_FORMAT => ("kicad_pcb",".kicad_pcb"),
        FOOTPRINT_FORMAT => ("footprint",".kicad_mod"),
        _ => return Err(Error::Unsupported("이 공개 형식의 네이티브 읽기가 준비되지 않았습니다.")),
    };
    if !name.ends_with(suffix)
    {
        return Err(Error::Unsupported("선택한 KiCad 형식의 원문 확장자가 다릅니다."));
    }
    let (root,_) = sexpr::parse(raw)?;
    let root = as_list(&root)?;
    if atom(root,0)? != expected
    {
        return Err(Error::Unsupported("선언과 같은 KiCad board 또는 footprint 원문이 필요합니다."));
    }
    let data = read_objects(root,format)?;
    let losses: Vec<_> = data["losses"].as_array().into_iter().flatten().map(|loss| {
        let mut loss = loss.clone();
        loss["path"] = json!(name);
        loss
    }).collect();
    Ok(json!({"schema":"rfad.pcb-parse/0.1","format":format,"records":[{"path":name,"data":data}],
        "mapping":[],"losses":losses,"raw_preservation_required":true,"manufacturing_verified":false,"physics_verified":false}))
}

/// @brief 루트와 부품의 소유 범위를 따라 KiCad 객체를 원문 순서로 읽는다.
fn read_objects(root: &[Node], format: &str) -> Result<Value>
{
    let is_board = format == BOARD_FORMAT;
    let nets = Nets::read(root)?;
    let mut output = Objects::default();
    let mut queue = VecDeque::new();
    if is_board
    {
        queue.push_back((root,None,None));
    }
    else
    {
        let (value,placement,owner) = footprint(root,true)?;
        output.footprints.push(value);
        queue.push_back((root,Some(placement),owner));
    }
    while let Some((parent,placement,owner)) = queue.pop_front()
    {
        for node in subexpressions(parent)
        {
            let kind = atom(node,0)?;
            match kind
            {
                "footprint" =>
                {
                    let (value,placement,owner) = footprint(node,false)?;
                    output.footprints.push(value);
                    queue.push_back((node,Some(placement),owner));
                }
                "segment" | "arc" | "via" =>
                {
                    output.shapes.push(track(node,kind,&nets,placement,&mut output.losses)?);
                }
                "pad" =>
                {
                    output.shapes.push(pad(node,&nets,placement,owner,&mut output.losses)?);
                }
                "zone" => zone(node,&nets,placement,owner,&mut output)?,
                "gr_line" | "gr_arc" | "gr_circle" | "gr_rect" | "gr_poly"
                | "fp_line" | "fp_arc" | "fp_circle" | "fp_rect" | "fp_poly" =>
                    graphic(node,&kind[3..],placement,owner,&mut output)?,
                other if !IGNORED.contains(&other) =>
                {
                    output.losses.push(json!({"code":"unsupported_token","token":kind,"owner":owner,"raw_preserved":true}));
                }
                _ => {}
            }
        }
    }
    output.losses.extend(output.shapes.iter().filter(|item| item["kind"] == "planar_region").map(|item| {
        json!({"code":"zone_rules_not_in_edit_model","owner":item["id"],"original_policy":item["fill_settings"],
            "message":ZONE_LOSS,"raw_preserved":true})
    }));
    let layers = if is_board
    {
        required(root,"layers")?[1..].iter().map(|row| {
            let row = as_list(row)?;
            Ok(json!({"ordinal":integer(row,0)?,"name":atom(row,1)?,"type":atom(row,2)?,
                "user_name":row.get(3).map(|_| atom(row,3)).transpose()?}))
        }).collect::<Result<Vec<_>>>()?
    }
    else
    {
        Vec::new()
    };
    let nets: Vec<_> = nets.order.iter().map(|code| json!({"code":code,"name":nets.names[code]})).collect();
    let mut report = serde_json::to_value(output)?;
    report.as_object_mut().expect("KiCad 개체 보고서의 필드가 필요합니다.").extend(Map::from_iter([
        ("schema".to_owned(),json!("rfad.kicad-read/0.1")),("format".to_owned(),json!(format)),
        ("version".to_owned(),json!(value(root,"version")?)),("layers".to_owned(),json!(layers)),
        ("nets".to_owned(),json!(nets)),("stackup".to_owned(),json!(stackup(root)?)),
        ("physical_material_defaults_authoritative".to_owned(),json!(false)),
    ]));
    Ok(report)
}

fn footprint(node: &[Node], standalone: bool) -> Result<(Value,Placement,Option<&str>)>
{
    let placed = if standalone {None} else {one(node,"at")?};
    let placement = Placement {
        origin_mm:placed.map(|row| point_row(row,None)).transpose()?.unwrap_or_default(),
        rotation_deg:placed.filter(|row| row.len() > 3).map(|row| number(row,3)).transpose()?.unwrap_or(0.0),
        side:if value(node,"layer")? == Some("B.Cu") {"bottom"} else {"top"},
    };
    let properties = children(node,"property").map(|row| Ok((atom(row,1)?,atom(row,2)?)))
        .collect::<Result<BTreeMap<_,_>>>()?;
    let attributes = one(node,"attr")?.map(atom_list).transpose()?.unwrap_or_default();
    let owner = identity(node)?;
    Ok((json!({"id":owner,"library_id":atom(node,1)?,"placement":placement,
        "properties":properties,"attributes":attributes,"technical_container":properties.get("TraceWaveContainer") == Some(&"true")}),
        placement,owner))
}

fn stackup(root: &[Node]) -> Result<Vec<Value>>
{
    let Some(setup) = one(root,"setup")? else
    {
        return Ok(Vec::new());
    };
    let Some(stack) = one(setup,"stackup")? else
    {
        return Ok(Vec::new());
    };
    children(stack,"layer").map(|row| Ok(json!({"name":atom(row,1)?,"type":value(row,"type")?,
        "thickness_mm":scalar(row,"thickness")?,"material":value(row,"material")?,
        "epsilon_r":scalar(row,"epsilon_r")?,"loss_tangent":scalar(row,"loss_tangent")?}))).collect()
}

fn track(node: &[Node], kind: &str, nets: &Nets<'_>, placement: Option<Placement>, losses: &mut Vec<Value>) -> Result<Value>
{
    let mut item = base(node,nets)?;
    if kind == "via"
    {
        unconsumed(node,&["at","size","drill","layers","net","uuid","tstamp"],losses)?;
        item.extend(pairs(json!({"kind":"via","center_mm":point(node,"at",None)?,"size_mm":required_scalar(node,"size")?,
            "finished_hole_diameter_mm":required_scalar(node,"drill")?,"layers":atom_list(required(node,"layers")?)?,
            "tool_diameter_mm":null})));
    }
    else
    {
        unconsumed(node,&["start","mid","end","width","layer","net","uuid","tstamp"],losses)?;
        let width = required_scalar(node,"width")?;
        item.insert("width_mm".to_owned(),json!(width));
        if kind == "segment"
        {
            item.extend(pairs(json!({"kind":"line_path","start_mm":point(node,"start",placement)?,
                "end_mm":point(node,"end",placement)?})));
        }
        else
        {
            item.insert("kind".to_owned(),json!("arc_path"));
            item.extend(arc(node,placement)?);
        }
    }
    Ok(Value::Object(item))
}

fn pad(node: &[Node], nets: &Nets<'_>, placement: Option<Placement>, owner: Option<&str>, losses: &mut Vec<Value>) -> Result<Value>
{
    unconsumed(node,&["at","size","layers","net","drill","uuid","tstamp","solder_mask_margin","solder_paste_margin",
        "solder_paste_margin_ratio","padstack"],losses)?;
    let kind = atom(node,2)?;
    let shape = atom(node,3)?;
    if !matches!(kind,"smd" | "thru_hole" | "np_thru_hole" | "connect") || !matches!(shape,"circle" | "rect" | "oval")
    {
        return Err(Error::Unsupported("지원하는 KiCad 패드 형식과 모양이 필요합니다."));
    }
    let at = required(node,"at")?;
    let size = required(node,"size")?;
    let angle = if at.len() > 3 {number(at,3)?} else {0.0};
    let mut item = base(node,nets)?;
    item.extend(pairs(json!({"kind":"pad","pad_type":kind,"pad_shape":shape,"number":atom(node,1)?,
        "center_mm":point_row(at,placement)?,"size_mm":[number(size,1)?,number(size,2)?],"rotation_deg":angle,
        "layers":atom_list(required(node,"layers")?)?,"footprint_id":owner,"drill":drill(node,kind)?,
        "solder_mask_margin":scalar(node,"solder_mask_margin")?,"solder_paste_margin":scalar(node,"solder_paste_margin")?,
        "solder_paste_margin_ratio":scalar(node,"solder_paste_margin_ratio")?})));
    if let Some(stack) = one(node,"padstack")?
    {
        item.insert("padstack_layers".to_owned(),padstack(stack,kind)?);
    }
    Ok(Value::Object(item))
}

fn padstack(stack: &[Node], kind: &str) -> Result<Value>
{
    let mode = required(stack,"mode")?;
    if kind != "thru_hole" || mode.len() != 2 || atom(mode,1)? != "custom"
    {
        return Err(Error::Unsupported("원형 관통 드릴의 층별 custom padstack만 지원합니다."));
    }
    let mut by_layer = Map::new();
    for row in &stack[1..]
    {
        let row = as_list(row)?;
        let tag = atom(row,0)?;
        if tag == "mode"
        {
            continue;
        }
        let name = atom(row,1)?;
        if tag != "layer" || row.len() != 4 || !name.ends_with(".Cu") || by_layer.contains_key(name)
        {
            return Err(Error::Unsupported("패드스택의 층 또는 추가 형상 규칙을 지원하지 않습니다."));
        }
        let shape = required(row,"shape")?;
        let size = required(row,"size")?;
        let dimensions = [number(size,1)?,number(size,2)?];
        let pad_shape = atom(shape,1)?;
        if shape.len() != 2 || size.len() != 3 || !matches!(pad_shape,"circle" | "rect")
            || dimensions.iter().any(|value| *value <= 0.0)
        {
            return Err(Error::Unsupported("층별 랜드는 양의 원형 및 사각형만 지원합니다."));
        }
        by_layer.insert(name.to_owned(),json!({"pad_shape":pad_shape,"size_mm":dimensions}));
    }
    Ok(Value::Object(by_layer))
}

fn drill(node: &[Node], kind: &str) -> Result<Value>
{
    let Some(drill) = one(node,"drill")? else
    {
        return Ok(Value::Null);
    };
    let oval = drill.get(1).and_then(text) == Some("oval");
    let start = if oval {2} else {1};
    let dimensions = drill[start..].iter().filter(|item| !matches!(item,Node::List(_)))
        .map(number_node).collect::<Result<Vec<_>>>()?;
    let size = match (oval,dimensions.as_slice())
    {
        (true,[width,height]) if *width > 0.0 && *height > 0.0 => [*width,*height],
        (false,[diameter]) if *diameter > 0.0 => [*diameter,*diameter],
        _ => return Err(Error::Schema("KiCad drill 치수가 유효하지 않습니다.")),
    };
    let offset = one(drill,"offset")?.map(|row| point_row(row,None)).transpose()?.unwrap_or_default();
    Ok(json!({"shape":if oval {"capsule"} else {"circle"},"size_mm":size,"offset_mm":offset,
        "plating":if kind == "np_thru_hole" {"unplated"} else {"plated"},"tool_diameter_mm":null}))
}

fn zone(node: &[Node], nets: &Nets<'_>, placement: Option<Placement>, owner: Option<&str>, output: &mut Objects) -> Result<()>
{
    unconsumed(node,&["polygon","filled_polygon","layer","net","uuid","tstamp","name","hatch","connect_pads",
        "min_thickness","fill","keepout"],&mut output.losses)?;
    let polygons = children(node,"polygon").map(|row| polygon(row,placement)).collect::<Result<Vec<_>>>()?;
    let (outer,holes) = polygons.split_first().ok_or(Error::Schema("KiCad zone 경계가 없습니다."))?;
    let fills = children(node,"filled_polygon").map(|row| polygon(row,placement)).collect::<Result<Vec<_>>>()?;
    let mut item = base(node,nets)?;
    item.extend(pairs(json!({"kind":"planar_region","outer_mm":outer,"holes_mm":holes,
        "filled_polygons_mm":fills,"footprint_id":owner})));
    if let Some(keepout) = one(node,"keepout")?
    {
        let prohibit = keepout[1..].iter().map(|row| {
            let row = as_list(row)?;
            Ok((atom(row,0)?,atom(row,1)? == "not_allowed"))
        }).collect::<Result<BTreeMap<_,_>>>()?;
        item.insert("prohibit".to_owned(),json!(prohibit));
        output.keepouts.push(Value::Object(item));
    }
    else
    {
        let connection = one(node,"connect_pads")?;
        let connect = connection.and_then(|row| row.get(1)).and_then(text);
        let clearance = connection.map(|row| scalar(row,"clearance")).transpose()?.map(|amount| amount.unwrap_or(0.0));
        let fill = one(node,"fill")?;
        let island_mode = fill.map(|row| value(row,"island_removal_mode")).transpose()?.flatten();
        let thermal_gap = fill.map(|row| scalar(row,"thermal_gap")).transpose()?.map(|amount| amount.unwrap_or(0.0));
        let fill = json!({"connect_pads":connect,"clearance_mm":clearance,"minimum_thickness_mm":scalar(node,"min_thickness")?.unwrap_or(0.0),
            "island_removal_mode":island_mode,"thermal_gap_mm":thermal_gap});
        item.insert("fill_settings".to_owned(),fill);
        output.shapes.push(Value::Object(item));
    }
    Ok(())
}

fn graphic(node: &[Node], kind: &str, placement: Option<Placement>, owner: Option<&str>, output: &mut Objects) -> Result<()>
{
    unconsumed(node,&["start","mid","end","center","pts","stroke","width","fill","layer","uuid","tstamp"],&mut output.losses)?;
    let id = identity(node)?;
    let layer = value(node,"layer")?;
    let stroke = one(node,"stroke")?.unwrap_or(node);
    let mut item = pairs(json!({"id":id,"kind":kind,"layer":layer,"footprint_id":owner,
        "width_mm":scalar(stroke,"width")?.unwrap_or(0.0),"fill":value(node,"fill")?.unwrap_or("none")}));
    match kind
    {
        "arc" => item.extend(arc(node,placement)?),
        "circle" =>
        {
            let center = point(node,"center",placement)?;
            let radius = distance(center,point(node,"end",placement)?);
            item.extend(pairs(json!({"center_mm":center,"radius_mm":radius})));
        }
        "poly" =>
        {
            item.insert("outer_mm".to_owned(),json!(polygon(node,placement)?));
        }
        "line" | "rect" =>
        {
            let [ax,ay] = point(node,"start",None)?;
            let [bx,by] = point(node,"end",None)?;
            let world = |p| placement.map_or(p, |place| place.world(p));
            item.extend(pairs(json!({"start_mm":world([ax,ay]),"end_mm":world([bx,by])})));
            if kind == "rect"
            {
                item.insert("outer_mm".to_owned(),json!([[ax,ay],[bx,ay],[bx,by],[ax,by]].map(world)));
            }
        }
        _ => return Err(Error::Unsupported("지원하지 않는 KiCad 윤곽 및 제조 그래픽입니다.")),
    }
    match layer
    {
        Some("Edge.Cuts") => output.edges.push(Value::Object(item)),
        Some("F.Mask" | "B.Mask" | "F.Paste" | "B.Paste" | "F.CrtYd" | "B.CrtYd") => output.artwork.push(Value::Object(item)),
        _ => output.losses.push(json!({"code":"unsupported_graphic_layer","id":id,"layer":layer,"raw_preserved":true})),
    }
    Ok(())
}

fn arc(node: &[Node], placement: Option<Placement>) -> Result<Map<String,Value>>
{
    let a = point(node,"start",placement)?;
    let m = point(node,"mid",placement)?;
    let b = point(node,"end",placement)?;
    let det = 2.0*(a[0]*(m[1]-b[1])+m[0]*(b[1]-a[1])+b[0]*(a[1]-m[1]));
    if det.abs() < 1e-18
    {
        return Err(Error::Geometry("KiCad 원호의 세 점이 같은 직선 위에 있습니다."));
    }
    let [aa,mm,bb] = [a,m,b].map(|[x,y]| x*x+y*y);
    let center = [(aa*(m[1]-b[1])+mm*(b[1]-a[1])+bb*(a[1]-m[1]))/det,
        (aa*(b[0]-m[0])+mm*(a[0]-b[0])+bb*(m[0]-a[0]))/det];
    let [start,mid,end] = [a,m,b].map(|p| (p[1]-center[1]).atan2(p[0]-center[0]).to_degrees().rem_euclid(360.0));
    let mut sweep = (end-start).rem_euclid(360.0);
    if (mid-start).rem_euclid(360.0) > sweep
    {
        sweep -= 360.0;
    }
    Ok(pairs(json!({"center_mm":center,"radius_mm":distance(center,a),"start_angle_deg":start,"sweep_angle_deg":sweep,
        "start_mm":a,"mid_mm":m,"end_mm":b})))
}

fn distance(a: Point, b: Point) -> f64
{
    (a[0]-b[0]).hypot(a[1]-b[1])
}

fn polygon(node: &[Node], placement: Option<Placement>) -> Result<Vec<Point>>
{
    let points = &required(node,"pts")?[1..];
    if !(3..=32768).contains(&points.len())
    {
        return Err(Error::Resource("KiCad polygon 꼭짓점 수가 상한을 벗어났습니다."));
    }
    points.iter().map(|point| {
        let row = as_list(point)?;
        if row.len() != 3 || atom(row,0)? != "xy"
        {
            return Err(Error::Unsupported("곡선 polygon contour는 KiCad 읽기 범위 밖입니다."));
        }
        point_row(row,placement)
    }).collect()
}

fn base(node: &[Node], nets: &Nets<'_>) -> Result<Map<String,Value>>
{
    let (code,name) = nets.reference(one(node,"net")?)?;
    Ok(pairs(json!({"id":identity(node)?,"layer":value(node,"layer")?,"net_code":code,"net_name":name})))
}

fn unconsumed(node: &[Node], allowed: &[&str], losses: &mut Vec<Value>) -> Result<()>
{
    let owner = identity(node)?;
    for child in subexpressions(node)
    {
        let kind = atom(child,0)?;
        if !allowed.contains(&kind)
        {
            losses.push(json!({"code":"unsupported_object_field","token":kind,"owner":owner,"raw_preserved":true}));
        }
    }
    Ok(())
}

fn identity(node: &[Node]) -> Result<Option<&str>>
{
    let uuid = value(node,"uuid")?;
    let tstamp = value(node,"tstamp")?;
    if uuid.is_some() && tstamp.is_some() && uuid != tstamp
    {
        return Err(Error::Schema("KiCad 객체 ID와 옛 tstamp가 충돌합니다."));
    }
    Ok(uuid.or(tstamp))
}

fn point(node: &[Node], key: &str, placement: Option<Placement>) -> Result<Point>
{
    point_row(required(node,key)?,placement)
}

fn point_row(node: &[Node], placement: Option<Placement>) -> Result<Point>
{
    let p = [number(node,1)?,-number(node,2)?];
    Ok(placement.map_or(p, |place| place.world(p)))
}

fn scalar(node: &[Node], key: &str) -> Result<Option<f64>>
{
    one(node,key)?.map(|row| number(row,1)).transpose()
}

fn required_scalar(node: &[Node], key: &str) -> Result<f64>
{
    number(required(node,key)?,1)
}

fn value<'a>(node: &'a [Node], key: &str) -> Result<Option<&'a str>>
{
    one(node,key)?.map(|row| atom(row,1)).transpose()
}

fn required<'a>(node: &'a [Node], key: &str) -> Result<&'a [Node]>
{
    one(node,key)?.ok_or(Error::Schema("KiCad 원문의 필수 단일 필드가 누락됐습니다."))
}

fn one<'a>(node: &'a [Node], key: &str) -> Result<Option<&'a [Node]>>
{
    let mut rows = children(node,key);
    let first = rows.next();
    if rows.next().is_some()
    {
        return Err(Error::Schema("KiCad 원문의 단일 필드가 중복됩니다."));
    }
    Ok(first)
}

fn children<'a,'b>(node: &'a [Node], key: &'b str) -> impl Iterator<Item=&'a [Node]> + use<'a,'b>
{
    subexpressions(node).filter(move |child| child.first().and_then(text) == Some(key))
}

fn subexpressions(node: &[Node]) -> impl Iterator<Item=&[Node]>
{
    node.iter().skip(1).filter_map(|child| match child {
        Node::List(row) => Some(row.as_slice()),
        _ => None,
    })
}

fn as_list(node: &Node) -> Result<&[Node]>
{
    match node
    {
        Node::List(rows) => Ok(rows),
        _ => Err(Error::Schema("KiCad 목록 표현식이 필요합니다.")),
    }
}

fn text(node: &Node) -> Option<&str>
{
    match node
    {
        Node::Symbol(value) | Node::Quoted(value) => Some(value),
        Node::List(_) => None,
    }
}

fn atom(node: &[Node], index: usize) -> Result<&str>
{
    node.get(index).and_then(text).ok_or(Error::Schema("KiCad 원문의 이름 또는 값이 유효하지 않습니다."))
}

fn atom_list(node: &[Node]) -> Result<Vec<&str>>
{
    node.iter().skip(1).map(|item| text(item).ok_or(Error::Schema("KiCad 토큰 목록의 값이 유효하지 않습니다."))).collect()
}

fn integer(node: &[Node], index: usize) -> Result<u32>
{
    let result = number(node,index)?;
    if result < 0.0 || result.fract() != 0.0
    {
        return Err(Error::Schema("KiCad net과 층 코드는 비음수 정수여야 합니다."));
    }
    Ok(result as u32)
}

fn number(node: &[Node], index: usize) -> Result<f64>
{
    number_node(node.get(index).ok_or(Error::Schema("KiCad 수치 성분이 누락됐습니다."))?)
}

fn number_node(node: &Node) -> Result<f64>
{
    let error = || Error::Schema("KiCad 숫자의 문법이 유효하지 않습니다.");
    let value = text(node).ok_or_else(error)?;
    let raw = value.strip_prefix(['+','-']).unwrap_or(value);
    if !raw.bytes().any(|byte| byte.is_ascii_digit()) || !raw.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.')
    {
        return Err(error());
    }
    let parsed = value.parse::<f64>().map_err(|_| error())?;
    if !parsed.is_finite() || parsed.abs() > 1e6
    {
        return Err(Error::Resource("KiCad 수치가 유한 상한을 벗어났습니다."));
    }
    Ok(parsed)
}

fn pairs(value: Value) -> Map<String,Value>
{
    match value
    {
        Value::Object(map) => map,
        _ => unreachable!("KiCad에 고정된 객체 필드가 필요합니다."),
    }
}

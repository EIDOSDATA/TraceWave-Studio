//! @brief 고정 PCB의 원래 적층, 구리와 기계 가공을 KiCad 보드 식으로 구성한다.

use super::{Board, Edge, Machining, aperture, boundary, edges, fill, id, known, profile_shape, quantity, records, through_lands, via};
use super::footprint::{Placement as Local, Selected};
use super::sexpr::{self, Node};
use crate::{Error, Result};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub(super) const FORMAT_VERSION: usize = 20260206;
const GENERATOR: &str = "TraceWaveStudio";
const SUPPORTED_LAYER_GAP_MM: f64 = 1e-6;

macro_rules! expr
{
    ($($item:expr),+ $(,)?) => { Node::List(vec![$(Node::from($item)),+]) };
}

type Point = [f64;2];
type NetMap<'a> = BTreeMap<&'a str,(usize,String)>;

pub(super) struct Model
{
    root: Node,
    counts: Counts,
}

#[derive(Default)]
struct Counts
{
    edges: usize,
    objects: usize,
    footprints: usize,
    artwork: usize,
    keepouts: usize,
    regions: Vec<Value>,
}

impl Model
{
    /// @brief 한 보드의 원문 모델을 서로 독립적으로 쓰고 다시 읽을 수 있도록 고정한다.
    pub(super) fn read(board: &Board<'_>) -> Result<Self>
    {
        let doc = board.document;
        let stack = records(&doc["stackup"]);
        let nets = nets(doc)?;
        let (layer_table,settings,thickness) = stackup(board,stack)?;
        let mut root = vec![Node::from("kicad_pcb"),expr!("version",Node::integer(FORMAT_VERSION)),
            expr!("generator",q(GENERATOR)?),expr!("generator_version",q("0.1")?),
            expr!("general",expr!("thickness",n(thickness)?)),expr!("paper",q("A4")?),layer_table,settings];
        let net_names = records(&doc["nets"]);
        for row in net_names
        {
            let (code,name) = &nets[id(row)?];
            root.push(expr!("net",Node::integer(*code),q(name)?));
        }
        let mut counts = Counts::default();
        let board_id = id(&doc["board"])?;
        let mut outer = outline(&[board.outline.clone()],board_id,"Edge.Cuts",Local::BOARD,false)?;
        counts.edges += outer.len();
        root.append(&mut outer);
        for row in &board.cutouts
        {
            let loops = boundary(&row["shape"],0.0)?;
            let mut cut = outline(&loops,id(row)?,"Edge.Cuts",Local::BOARD,false)?;
            counts.edges += cut.len();
            root.append(&mut cut);
        }
        let geometry = records(&doc["geometry"]);
        let shapes = records(&board.scene["shapes"]);
        let owners = board.footprints.iter().flat_map(|owner| records(&owner["members"]).iter().map(|member| {
            (member["collection"].as_str().unwrap_or_default(), member["id"].as_str().unwrap_or_default())
        })).collect::<BTreeSet<_>>();
        let land_holes = through_lands(&board.holes,&board.footprints,geometry,shapes,&board.conductors)?;
        let bundled = board.holes.iter().filter(|hole| hole["id"].as_str().is_some_and(|id| land_holes.contains(id)))
            .flat_map(|hole| records(&hole["plating"]["pad_ids"])).filter_map(Value::as_str).collect::<BTreeSet<_>>();
        let machining = board.machining(&land_holes)?;
        let vias = via::read(doc,geometry,shapes,&board.outline)?;
        let mut content = Content {board,nets,shapes,geometry,land_holes,bundled,counts,machining:Some(machining),vias};
        for row in geometry.iter().filter(|row| row["include_in_export"] == true)
        {
            let identity = id(row)?;
            if owners.contains(&("geometry",identity)) || content.bundled.contains(identity)
            {
                continue;
            }
            let shape = find(shapes,identity)?;
            if row["kind"] == "pad"
            {
                root.push(wrapper(identity,"TraceWave standalone geometry",content.pad(row,shape,"",Local::BOARD,false)?)?);
                content.counts.footprints += 1;
                content.counts.objects += 1;
            }
            else
            {
                let mut items = content.copper(row,shape)?;
                content.counts.objects += items.len();
                root.append(&mut items);
            }
        }
        for row in &board.holes
        {
            let identity = id(row)?;
            if !owners.contains(&("holes",identity))
            {
                root.push(wrapper(identity,"TraceWave mechanical bore",content.hole(row,"",Local::BOARD,false)?)?);
                content.counts.footprints += 1;
                content.counts.objects += 1;
            }
        }
        for owner in &board.footprints
        {
            root.push(content.footprint(owner,false)?);
            content.counts.footprints += 1;
        }
        for row in records(&doc["pcb"]["apertures"])
        {
            if !owners.contains(&("apertures",id(row)?))
            {
                root.extend(content.artwork(row,Local::BOARD,false)?);
            }
        }
        for keepout in records(&doc["pcb"]["keepouts"])
        {
            if !owners.contains(&("keepouts",id(keepout)?))
            {
                root.extend(content.keepout(keepout,Local::BOARD)?);
            }
        }
        let root = Node::List(root);
        root.validate_size()?;
        Ok(Self {root,counts:content.counts})
    }

    /// @brief 원래 부품 하나를 로컬 원점과 독립 핀 번호로 기록한다.
    pub(super) fn read_footprint(board: &Board<'_>, selected: &Selected<'_>) -> Result<Self>
    {
        let geometry = records(&board.document["geometry"]);
        let shapes = records(&board.scene["shapes"]);
        stackup(board,records(&board.document["stackup"]))?;
        let nets = nets(board.document)?;
        let mut content = Content {board,nets,shapes,geometry,land_holes:BTreeSet::new(),bundled:BTreeSet::new(),
            counts:Counts::default(),machining:None,vias:Vec::new()};
        let root = content.footprint(selected.owner,true)?;
        root.validate_size()?;
        content.counts.footprints = 1;
        Ok(Self {root,counts:content.counts})
    }

    /// @brief 수신용 보드나 단독 부품의 실제 UTF-8 바이트를 생성한다.
    pub(super) fn encode(&self) -> Result<Vec<u8>>
    {
        self.root.encode()
    }

    /// @brief 읽은 식의 객체, 순서, 인용 이름과 기하 토큰을 봉인 모델과 비교한다.
    pub(super) fn verify(&self, raw: &[u8]) -> Result<Value>
    {
        let (actual,nodes) = sexpr::parse(raw)?;
        if actual != self.root
        {
            return Err(Error::Integrity("KiCad 보드를 다시 읽은 적층, 객체 또는 좌표가 고정 입력과 다릅니다."));
        }
        Ok(json!({"reader":"bounded S-expression parser","nodes":nodes,"shapes":self.counts.objects,
            "edge_segments":self.counts.edges,"footprints":self.counts.footprints,"artwork_shapes":self.counts.artwork,
            "keepout_zones":self.counts.keepouts,"regions":self.counts.regions}))
    }
}

struct Content<'a>
{
    board: &'a Board<'a>,
    nets: NetMap<'a>,
    shapes: &'a [Value],
    geometry: &'a [Value],
    land_holes: BTreeSet<&'a str>,
    bundled: BTreeSet<&'a str>,
    counts: Counts,
    machining: Option<Machining<'a>>,
    vias: Vec<via::Via<'a>>,
}

impl Content<'_>
{
    fn shape(&self, identity: &str) -> Result<&Value>
    {
        find(self.shapes,identity)
    }

    fn layer(&self, row: &Value, field: &str) -> Result<&str>
    {
        row[field].as_str().and_then(|id| self.board.targets.get(id)).map(String::as_str)
            .ok_or(Error::Reference("KiCad 대응표에 실제 도체 또는 사용 제조층이 없습니다."))
    }

    /// @brief 원래 선폭·원호 중심선·실제 적층 관통 비아를 편집 가능한 구리로 변환한다.
    fn copper(&mut self, original: &Value, shape: &Value) -> Result<Vec<Node>>
    {
        if original["kind"] == "planar_region"
        {
            return Ok(vec![self.region(original,shape)?]);
        }
        let layer = self.layer(original,"layer_id")?;
        let identity = id(original)?;
        let net = &original["net_id"];
        let connection = || net_reference(net,&self.nets,false)?.ok_or(Error::Integrity("KiCad 연결 코드가 필요합니다."));
        match original["kind"].as_str()
        {
            Some("line_path") =>
            {
                Ok(vec![expr!("segment",position("start",edges::point(&shape["start"])?)?,
                    position("end",edges::point(&shape["end"])?)?,expr!("width",n(known(&shape["width"])?)?),
                    expr!("layer",q(layer)?),connection()?,uuid(identity)?)])
            }
            Some("arc_path") =>
            {
                let center = edges::point(&shape["center"])?;
                let start = known(&shape["start_angle"])?;
                let sweep = known(&shape["sweep_angle"])?;
                let radius = known(&shape["radius"])?;
                let width = known(&shape["width"])?;
                let count = if sweep.abs() >= 359.999999 {2} else {1};
                (0..count).map(|index| {
                    let sub_id = if count == 1 {identity.to_owned()} else {part_id(identity,&index.to_string())?};
                    let at = |fraction| edges::polar(center,radius,start+sweep*(f64::from(index)+fraction)/f64::from(count));
                    Ok(expr!("arc",position("start",at(0.0))?,position("mid",at(0.5))?,position("end",at(1.0))?,
                        expr!("width",n(width)?),expr!("layer",q(layer)?),connection()?,uuid(&sub_id)?))
                }).collect()
            }
            Some("via") =>
            {
                let end = self.layer(original,"end_layer_id")?;
                if !matches!((layer,end),("B.Cu","F.Cu") | ("F.Cu","B.Cu")) || original["fill"] != "none"
                {
                    return Err(Error::Unsupported("이 KiCad 보드 발행은 내부를 채우지 않은 전체 적층 관통 비아를 지원합니다."));
                }
                let drill = edges::positive(&shape["finished_hole_diameter"])?;
                let wall = edges::positive(&shape["plating_thickness"])?;
                Ok(vec![expr!("via",position("at",edges::point(&shape["center"])?)?,expr!("size",n(drill+2.0*wall)?),
                    expr!("drill",n(drill)?),expr!("layers",q(layer)?,q(end)?),connection()?,uuid(identity)?)])
            }
            _ => Err(Error::Unsupported("편집 가능한 KiCad 보드 구리 형식이 필요합니다.")),
        }
    }

    /// @brief 편집 경계는 원본 윤곽으로 쓰고 실제 가공 뒤의 구리만 초기 채움으로 기록한다.
    fn region(&mut self, source: &Value, shape: &Value) -> Result<Node>
    {
        let layer = self.layer(source,"layer_id")?;
        let identity = id(source)?;
        let net = match source["net_id"].as_str()
        {
            Some(id) => self.nets.get(id).map(|record| record.1.as_str())
                .ok_or(Error::Connectivity("KiCad 구리 영역의 net을 고정 원본에서 찾을 수 없습니다."))?,
            None => "",
        };
        let mut fields = zone(identity,layer,expr!("net",q(net)?))?;
        fields.push(expr!("fill","yes",expr!("thermal_gap","0"),expr!("thermal_bridge_width","0.001"),
            expr!("island_removal_mode","1")));
        let original = edges::shape(shape)?;
        for border in &original
        {
            let points = polygon_points(border,Local::BOARD)?;
            fields.push(expr!("polygon",pts(&points,Local::BOARD)?));
        }
        let actual_layer = find(records(&self.board.document["stackup"]),source["layer_id"].as_str().unwrap_or_default())?;
        let machining = self.machining.as_ref().ok_or(Error::Integrity("KiCad 영역에 가공 경계가 필요합니다."))?;
        let effective = machining.copper(shape,actual_layer,&self.vias)?;
        let fill = fill::partition(&effective)?;
        for polygon in &fill.polygons
        {
            fields.push(expr!("filled_polygon",expr!("layer",q(layer)?),pts(polygon,Local::BOARD)?));
        }
        self.counts.regions.push(json!({"source_id":identity,"boundary_loops":original.len(),
            "machined_loops":effective.len(),"boundary_vertices":fill.boundary_vertices,
            "cache_polygons":fill.polygons.len(),"cache_area_mm2":fill.material_mm2}));
        Ok(Node::List(fields))
    }

    /// @brief 실제 단일 도체층에 패드를 쓰고 다른 도체, 마스크 또는 페이스트를 자동 추가하지 않는다.
    fn pad(&self, source: &Value, shape: &Value, number: &str, local: Local, standalone: bool) -> Result<Node>
    {
        let center = local.point(edges::point(&shape["center"])?);
        let [w,h] = edges::point(&shape["size"])?;
        let rotation = known(&shape["rotation"])?-if standalone {local.angle} else {0.0};
        let mut body = vec![Node::from("pad"),q(number)?,Node::from("smd"),pad_kind(shape)?,
            at(center,rotation)?,expr!("size",n(w)?,n(h)?),expr!("layers",q(self.layer(source,"layer_id")?)?)];
        if !standalone
        {
            body.extend(net_reference(&source["net_id"],&self.nets,true)?);
        }
        body.push(uuid(id(shape)?)?);
        Ok(Node::List(body))
    }

    /// @brief 완성 홀과 슬롯의 실제 드릴 및 도금 외경을 구분해 출력한다.
    fn hole(&self, hole: &Value, number: &str, local: Local, standalone: bool) -> Result<Node>
    {
        let identity = id(hole)?;
        let shape = &hole["shape"];
        let metal = &hole["plating"];
        let plated = metal["state"] == "plated";
        let slot = shape["kind"] == "capsule";
        let (width,length) = if slot
        {
            (known(&shape["finished_width_mm"])?,known(&shape["finished_length_mm"])?)
        }
        else
        {
            let size = known(&shape["diameter_mm"])?;
            (size,size)
        };
        let center = local.point(edges::point(&shape["center_mm"])?);
        let mut angle = shape["rotation_deg"].as_f64().unwrap_or(0.0)-if standalone {local.angle} else {0.0};
        let mut custom = None;
        let (kind,size) = if self.land_holes.contains(identity)
        {
            let pads = self.land_pads(metal)?;
            let first = pads.first().ok_or(Error::Integrity("관통 홀의 상부 패드가 필요합니다."))?.1;
            let same_circular = pads.iter().all(|(_,pad)| pad["pad_shape"] == "circle" && pad["size"] == first["size"]);
            if !same_circular
            {
                if let Some((_,rect)) = pads.iter().find(|(_,pad)| pad["pad_shape"] == "rectangle")
                {
                    angle = known(&rect["rotation"])?;
                }
                let mut stack = vec![Node::from("padstack"),expr!("mode","custom")];
                for (layer,pad) in pads.iter().skip(1)
                {
                    let [w,h] = edges::point(&pad["size"])?;
                    stack.push(expr!("layer",q(layer)?,expr!("shape",pad_kind(pad)?),expr!("size",n(w)?,n(h)?)));
                }
                custom = Some(Node::List(stack));
            }
            (pad_kind(first)?,edges::point(&first["size"])?)
        }
        else
        {
            let wall = if plated {edges::positive(&metal["thickness_mm"])?} else {0.0};
            (Node::from(if slot {"oval"} else {"circle"}),[length+2.0*wall,width+2.0*wall])
        };
        let drill = if slot {expr!("drill","oval",n(length)?,n(width)?)} else {expr!("drill",n(width)?)};
        let mut body = vec![Node::from("pad"),q(number)?,Node::from(if plated {"thru_hole"} else {"np_thru_hole"}),kind,
            at(center,angle)?,expr!("size",n(size[0])?,n(size[1])?),drill,expr!("layers",q("*.Cu")?)];
        if !standalone
        {
            body.extend(net_reference(&metal["net_id"],&self.nets,true)?);
        }
        body.push(uuid(identity)?);
        body.extend(custom);
        Ok(Node::List(body))
    }

    fn land_pads(&self, metal: &Value) -> Result<Vec<(&str,&Value)>>
    {
        self.board.conductors.iter().rev().map(|layer| {
            let source = self.geometry.iter().find(|row| row["layer_id"] == layer["id"] && records(&metal["pad_ids"]).contains(&row["id"]))
                .ok_or(Error::Integrity("관통 홀에 대응하는 실제 층별 랜드가 없습니다."))?;
            Ok((self.layer(source,"layer_id")?,self.shape(id(source)?)?))
        }).collect()
    }

    /// @brief 부품의 원래 위치와 핀 소유를 유지하며 world 형상을 한 번만 상대 좌표로 바꾼다.
    fn footprint(&mut self, owner: &Value, standalone: bool) -> Result<Node>
    {
        let placement = &owner["placement"];
        let local = Local::read(placement)?;
        let identity = id(owner)?;
        let side = match placement["side"].as_str()
        {
            Some("top") => "F",
            Some("bottom") => "B",
            _ => return Err(Error::Geometry("KiCad 풋프린트의 실제 배치 면이 필요합니다.")),
        };
        let name = owner["library_id"].as_str().or(owner["name"].as_str()).ok_or(Error::Integrity("풋프린트 원본 이름이 필요합니다."))?;
        let mut body = vec![Node::from("footprint"),q(name)?];
        if standalone
        {
            body.extend([expr!("version",Node::integer(FORMAT_VERSION)),expr!("generator",q(GENERATOR)?)]);
        }
        body.extend([expr!("layer",q(&format!("{side}.Cu"))?),uuid(identity)?]);
        if !standalone
        {
            body.push(at(local.center,local.angle)?);
        }
        for (label,key) in [("Reference","reference"),("Value","value")]
        {
            if let Some(value) = owner[key].as_str()
            {
                body.push(property(label,value,&format!("{side}.Fab"))?);
            }
        }
        let pins = records(&owner["pins"]);
        for entry in records(&owner["members"])
        {
            let identity = id(entry)?;
            match entry["collection"].as_str()
            {
                Some("geometry") if self.bundled.contains(identity) => (),
                Some("geometry") =>
                {
                    let source = find(self.geometry,identity)?;
                    let shape = self.shape(identity)?;
                    if source["kind"] != "pad" || source["include_in_export"] != true
                    {
                        return Err(Error::Unsupported("KiCad 풋프린트 소유 구리에는 발행에 포함한 실제 패드가 필요합니다."));
                    }
                    let number = pins.iter().find(|pin| records(&pin["pad_ids"]).contains(&entry["id"]))
                        .and_then(|pin| pin["number"].as_str()).unwrap_or_default();
                    body.push(self.pad(source,shape,number,local,standalone)?);
                    self.counts.objects += 1;
                }
                Some("holes") =>
                {
                    let hole = find(&self.board.holes,identity)?;
                    let number = pins.iter().find(|pin| pin["hole_id"] == entry["id"])
                        .and_then(|pin| pin["number"].as_str()).unwrap_or_default();
                    body.push(self.hole(hole,number,local,standalone)?);
                    self.counts.objects += 1;
                }
                Some("apertures") =>
                {
                    let row = find(records(&self.board.document["pcb"]["apertures"]),identity)?;
                    body.extend(self.artwork(row,local,true)?);
                }
                Some("keepouts") =>
                {
                    let row = find(records(&self.board.document["pcb"]["keepouts"]),identity)?;
                    body.extend(self.keepout(row,local)?);
                }
                _ => return Err(Error::Unsupported("지원하지 않는 KiCad 풋프린트 소유 객체입니다.")),
            }
        }
        if !owner["placement_envelope"].is_null()
        {
            let outline_curves = boundary(&owner["placement_envelope"],0.0)?;
            body.extend(outline(&outline_curves,identity,&format!("{side}.CrtYd"),local,true)?);
        }
        Ok(Node::List(body))
    }

    /// @brief 사용하기로 명시한 제조층의 개구를 실제 artwork 도형으로 기록한다.
    fn artwork(&mut self, row: &Value, local: Local, owned: bool) -> Result<Vec<Node>>
    {
        let layer = self.layer(row,"artwork_layer_id")?;
        let identity = id(row)?;
        let shape = aperture(self.board.document,row)?;
        let loops = boundary(&shape,0.0)?;
        let objects = match shape["kind"].as_str()
        {
            Some("circle") =>
            {
                let center = edges::point(&shape["center_mm"])?;
                let radius = edges::positive(&shape["diameter_mm"])?/2.0;
                vec![circle(identity,center,[center[0]+radius,center[1]],layer,local,owned,true)?]
            }
            Some("capsule") =>
            {
                let [capsule] = loops.as_slice() else
                {
                    return Err(Error::Integrity("KiCad 슬롯 개구의 원본 경계가 하나여야 합니다."));
                };
                let [Edge::Line {start:a,end:b}, Edge::Arc {center:p,radius,..},
                    Edge::Line {start:c,end:d}, Edge::Arc {center:q,..}] = capsule.as_slice() else
                {
                    return Err(Error::Integrity("KiCad 슬롯 개구의 직선과 원호 순서가 다릅니다."));
                };
                vec![circle(&part_id(identity,"cap0")?,*q,[q[0]+radius,q[1]],layer,local,owned,true)?,
                    circle(&part_id(identity,"cap1")?,*p,[p[0]+radius,p[1]],layer,local,owned,true)?,
                    graphic_polygon(&part_id(identity,"polygon0")?,&[*a,*b,*c,*d],layer,local,owned)?]
            }
            _ =>
            {
                if let [border] = loops.as_slice()
                {
                    let points = polygon_points(border,local)?;
                    vec![graphic_polygon(identity,&points,layer,Local::BOARD,owned)?]
                }
                else
                {
                    let ordered = loops.iter().map(|border| polygon_points(border,local).map(|p| edges::polygon(&p)))
                        .collect::<Result<Vec<_>>>()?;
                    let pieces = fill::partition(&ordered)?;
                    pieces.polygons.iter().enumerate().map(|(index,polygon)| {
                        graphic_polygon(&part_id(identity,&format!("polygon{index}"))?,polygon,layer,Local::BOARD,owned)
                    }).collect::<Result<_>>()?
                }
            }
        };
        self.counts.artwork += objects.len();
        Ok(objects)
    }

    /// @brief 명시 PCB 금지 규칙을 실제 선택 도체층의 KiCad 영역으로 변환한다.
    fn keepout(&mut self, row: &Value, local: Local) -> Result<Vec<Node>>
    {
        let shape = profile_shape(self.board.document,&row["shape"])?;
        if shape["kind"] != "polygon"
        {
            return Err(Error::Unsupported("KiCad keepout은 명시 직선 다각형 경계를 지원합니다."));
        }
        let layers = records(&row["layer_ids"]).iter()
            .map(|layer| self.board.targets.get(layer.as_str().unwrap_or_default()).map(String::as_str)
                .ok_or(Error::Reference("PCB 금지 영역에 대응하는 도체층이 없습니다."))).collect::<Result<Vec<_>>>()?;
        if layers.is_empty()
        {
            return Err(Error::Unsupported("KiCad 금지 영역에는 명시 도체층 목록이 필요합니다."));
        }
        let outer = edges::points(&shape["outer_mm"])?;
        let holes = records(&shape["holes_mm"]).iter().map(edges::points).collect::<Result<Vec<_>>>()?;
        let mut zones = Vec::new();
        for (index,layer) in layers.into_iter().enumerate()
        {
            let identity = part_id(id(row)?,&index.to_string())?;
            let mut rules = vec![Node::from("keepout")];
            for (source,target) in [("tracks","tracks"),("vias","vias"),("pads","pads"),("copper_pours","copperpour"),("footprints","footprints")]
            {
                let allowed = if row["prohibit"][source] == true {"not_allowed"} else {"allowed"};
                rules.push(expr!(target,allowed));
            }
            let mut fields = zone(&identity,layer,expr!("net","0"))?;
            fields.push(Node::List(rules));
            for points in std::iter::once(&outer).chain(&holes)
            {
                fields.push(expr!("polygon",pts(points,local)?));
            }
            zones.push(Node::List(fields));
        }
        self.counts.keepouts += zones.len();
        Ok(zones)
    }
}

/// @brief 수신기의 형상 표시 허용값은 원본 제조 조건과 분리해 동반 파일에 기록한다.
pub(super) fn project_settings() -> Value
{
    json!({"meta":{"filename":"board.kicad_pro","version":3},"board":{"design_settings":{"meta":{"version":2},
        "rules":{"min_clearance":0,"min_copper_edge_clearance":0,"min_hole_clearance":0,"min_track_width":0,
            "min_via_annular_width":0,"max_error":0.0001},"rule_severities":{}}},
        "net_settings":{"classes":[{"name":"Default","clearance":0}],"meta":{"version":4}}})
}

/// @brief 실제 재료와 두께를 보존하고 기술상 기본 그림층과 원본 도체층을 구분한다.
fn stackup(board: &Board<'_>, stack: &[Value]) -> Result<(Node,Node,f64)>
{
    let mut rows = vec![Node::from("layers")];
    let count = board.conductors.len();
    for (index,layer) in board.conductors.iter().rev().enumerate()
    {
        let code = if index+1 == count {2} else {index*2+2*usize::from(index != 0)};
        rows.push(expr!(Node::integer(code),q(&board.targets[id(layer)?])?,"signal"));
    }
    for (code,name) in [(1,"F.Mask"),(3,"B.Mask"),(13,"F.Paste"),(15,"B.Paste"),(25,"Edge.Cuts"),
        (31,"F.CrtYd"),(29,"B.CrtYd"),(35,"F.Fab"),(33,"B.Fab")]
    {
        rows.push(expr!(Node::integer(code),q(name)?,"user"));
    }
    let doc = board.document;
    let mut section = vec![Node::from("stackup")];
    let mut bare_dielectric = 0;
    let mut previous_bottom = None::<f64>;
    let mut extent = None;
    for layer in stack.iter().rev()
    {
        let z = known(&quantity(doc,&layer["z_min"],"length","mm")?)?;
        let thickness = edges::positive(&quantity(doc,&layer["thickness"],"length","mm")?)?;
        if previous_bottom.is_some_and(|lower| (lower-z-thickness).abs() > SUPPORTED_LAYER_GAP_MM)
        {
            return Err(Error::Unsupported("KiCad 보드 발행은 빈 간격이 없는 명시 연속 적층을 지원합니다."));
        }
        previous_bottom = Some(z);
        extent.get_or_insert(z+thickness);
        let (name,kind) = if layer["role"] == "conductor"
        {
            (board.targets[id(layer)?].clone(),"copper")
        }
        else
        {
            bare_dielectric += 1;
            (format!("dielectric {bare_dielectric}"),"core")
        };
        let mut row = vec![Node::from("layer"),q(&name)?,expr!("type",q(kind)?),expr!("thickness",n(thickness)?)];
        if let Some(material_id) = layer["material_id"].as_str()
        {
            let material = find(records(&doc["materials"]),material_id)?;
            row.push(expr!("material",q(material["name"].as_str().ok_or(Error::Integrity("봉인 재료 이름이 필요합니다."))?)?));
            if kind == "core"
            {
                for (key,label) in [("epsilon_r","epsilon_r"),("tan_delta","loss_tangent")]
                {
                    if let Some(value) = quantity(doc,&material[key],"dimensionless","1")?.as_f64()
                    {
                        row.push(expr!(label,n(value)?));
                    }
                }
            }
        }
        section.push(Node::List(row));
    }
    let thickness = extent.zip(previous_bottom).map(|(upper,lower)| upper-lower)
        .ok_or(Error::Geometry("KiCad 보드의 실제 전체 적층 두께를 읽을 수 없습니다."))?;
    let settings = expr!("setup",Node::List(section),expr!("pad_to_mask_clearance","0"),expr!("aux_axis_origin","0","0"),
        expr!("grid_origin","0","0"));
    Ok((Node::List(rows),settings,thickness))
}

/// @brief net은 원문 ID로 연결하고 수신기가 합칠 같은 이름의 별개 net을 차단한다.
fn nets(doc: &Value) -> Result<NetMap<'_>>
{
    let mut result = BTreeMap::new();
    let mut names = BTreeSet::new();
    for (index,net) in records(&doc["nets"]).iter().enumerate()
    {
        let name = net["name"].as_str().filter(|name| !name.is_empty())
            .map_or_else(|| format!("net-{}",index+1),str::to_owned);
        if !names.insert(name.clone())
        {
            return Err(Error::Unsupported("같은 net 이름은 수신기가 병합할 수 있으므로 각 원본 이름을 구분하십시오."));
        }
        result.insert(id(net)?,(index+1,name));
    }
    Ok(result)
}

fn net_reference(identity: &Value, nets: &NetMap<'_>, named: bool) -> Result<Option<Node>>
{
    let Some(id) = identity.as_str() else
    {
        return Ok((!named).then(|| expr!("net","0")));
    };
    let (code,name) = nets.get(id).ok_or(Error::Connectivity("KiCad 도체의 net 참조가 고정 원본에 없습니다."))?;
    if named
    {
        Ok(Some(expr!("net",Node::integer(*code),q(name)?)))
    }
    else
    {
        Ok(Some(expr!("net",Node::integer(*code))))
    }
}

/// @brief 보드와 내부 절삭 및 부품 외곽의 선과 원호를 서로 다른 수신 그림층에 기록한다.
fn outline(loops: &[Vec<Edge>], identity: &str, layer: &str, local: Local, owned: bool) -> Result<Vec<Node>>
{
    let mut result = Vec::new();
    for (loop_index,border) in loops.iter().enumerate()
    {
        for (index,edge) in border.iter().enumerate()
        {
            let sub_id = if owned
            {
                part_id(identity,&format!("courtyard:{loop_index}:{index}"))?
            }
            else if border.len() == 1
            {
                identity.to_owned()
            }
            else
            {
                part_id(identity,&format!("edge{index}"))?
            };
            let stroke = || expr!("stroke",expr!("width","0.05"),expr!("type","solid"));
            let (line,arc) = if owned {("fp_line","fp_arc")} else {("gr_line","gr_arc")};
            let node = match *edge
            {
                Edge::Line {start,end} => expr!(line,position("start",local.point(start))?,position("end",local.point(end))?,
                    stroke(),expr!("layer",q(layer)?),uuid(&sub_id)?),
                Edge::Arc {center,radius,start,sweep} if sweep.abs() >= 359.999999 =>
                {
                    circle(&sub_id,center,edges::polar(center,radius,start),layer,local,owned,false)?
                }
                Edge::Arc {center,radius,start,sweep} =>
                {
                    let point = |fraction| local.point(edges::polar(center,radius,start+sweep*fraction));
                    expr!(arc,position("start",point(0.0))?,position("mid",point(0.5))?,position("end",point(1.0))?,
                        stroke(),expr!("layer",q(layer)?),uuid(&sub_id)?)
                }
            };
            result.push(node);
        }
    }
    Ok(result)
}

fn circle(identity: &str, center: Point, end: Point, layer: &str, local: Local, owned: bool, filled: bool) -> Result<Node>
{
    Ok(expr!(if owned {"fp_circle"} else {"gr_circle"},position("center",local.point(center))?,position("end",local.point(end))?,
        expr!("stroke",expr!("width",if filled {"0"} else {"0.05"}),expr!("type","solid")),
        expr!("fill",if filled {"solid"} else {"none"}),expr!("layer",q(layer)?),uuid(identity)?))
}

/// @brief 직선 다각형의 원래 순서를 유지하며 필요한 경우 부품 상대 원점을 적용한다.
fn polygon_points(border: &[Edge], local: Local) -> Result<Vec<Point>>
{
    border.iter().map(|edge| match edge {
        Edge::Line {start,..} => Ok(local.point(*start)),
        _ => Err(Error::Integrity("직선 다각형 원본에 원호가 있습니다.")),
    }).collect()
}

fn graphic_polygon(identity: &str, points: &[Point], layer: &str, local: Local, owned: bool) -> Result<Node>
{
    Ok(expr!(if owned {"fp_poly"} else {"gr_poly"},pts(points,local)?,
        expr!("stroke",expr!("width","0"),expr!("type","solid")),expr!("fill","solid"),expr!("layer",q(layer)?),uuid(identity)?))
}

fn zone(identity: &str, layer: &str, net: Node) -> Result<Vec<Node>>
{
    Ok(vec![Node::from("zone"),net,expr!("layer",q(layer)?),uuid(identity)?,expr!("name",q(&format!("TraceWave:{identity}"))?),
        expr!("hatch","edge","0.5"),expr!("connect_pads","yes",expr!("clearance","0")),expr!("min_thickness","0.001")])
}

fn wrapper(identity: &str, name: &str, child: Node) -> Result<Node>
{
    Ok(expr!("footprint",q(name)?,expr!("layer",q("F.Cu")?),expr!("at","0","0"),uuid(&part_id(identity,"container")?)?,
        expr!("attr","board_only","exclude_from_pos_files","exclude_from_bom"),property("TraceWaveContainer","true","F.Fab")?,child))
}

fn property(key: &str, value: &str, layer: &str) -> Result<Node>
{
    Ok(expr!("property",q(key)?,q(value)?,expr!("at","0","0"),expr!("layer",q(layer)?),expr!("hide","yes"),
        expr!("effects",expr!("font",expr!("size","1","1"),expr!("thickness","0.15")))))
}

fn pad_kind(shape: &Value) -> Result<Node>
{
    match shape["pad_shape"].as_str()
    {
        Some("circle") => Ok(Node::from("circle")),
        Some("rectangle") => Ok(Node::from("rect")),
        _ => Err(Error::Unsupported("KiCad 패드의 원형 또는 사각형 외형이 필요합니다.")),
    }
}

fn find<'a>(rows: &'a [Value], identity: &str) -> Result<&'a Value>
{
    rows.iter().find(|row| row["id"] == identity).ok_or(Error::Reference("봉인 원본의 KiCad 객체 참조를 찾을 수 없습니다."))
}

fn part_id(identity: &str, role: &str) -> Result<String>
{
    let original = Uuid::parse_str(identity).map_err(|_| Error::Integrity("KiCad 원본 UUID가 유효하지 않습니다."))?;
    Ok(Uuid::new_v5(&original,role.as_bytes()).to_string())
}

fn uuid(identity: &str) -> Result<Node>
{
    Ok(expr!("uuid",q(identity)?))
}

fn at([x,y]: Point, rotation: f64) -> Result<Node>
{
    Ok(expr!("at",n(x)?,n(-y)?,n(rotation)?))
}

fn position(name: &str, [x,y]: Point) -> Result<Node>
{
    Ok(expr!(name,n(x)?,n(-y)?))
}

fn pts(points: &[Point], local: Local) -> Result<Node>
{
    let mut result = vec![Node::from("pts")];
    for &point in points
    {
        result.push(position("xy",local.point(point))?);
    }
    Ok(Node::List(result))
}

fn q(value: &str) -> Result<Node>
{
    Node::quoted(value)
}

fn n(value: f64) -> Result<Node>
{
    Node::decimal(value)
}

//! @brief 봉인 PCB의 제조 층 대응과 1:1 KiCad 보드 검토를 계산한다.

use super::{Edge, INK, COPPER, RESPONSE_BYTES, diagnostic, edges, via};
use crate::project::{Project, canvas_scene};
use crate::project::network_import::quantity::unit_scale;
use crate::{Error, Result, canonical_bytes, canonical_hash};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub(in crate::project) mod cam;
mod footprint;
pub(in crate::project) mod import;
mod sexpr;
mod fill;
mod writer;
mod package;
mod registration;

pub(crate) const BOARD_PROFILE: &str = "rfad.exchange.kicad-board/0.1";
pub(crate) const BOARD_FORMAT: &str = "kicad_pcb";
const BOARD_PRODUCER: &str = "tracewave.kicad-board/0.1";
pub(crate) const FOOTPRINT_PROFILE: &str = "rfad.exchange.kicad-footprint/0.1";
pub(crate) const FOOTPRINT_FORMAT: &str = "kicad_mod";
const FOOTPRINT_PRODUCER: &str = "tracewave.kicad-footprint/0.1";

/// @brief 파일 구조와 소유 범위를 함께 선택하는 두 KiCad 프로파일이다.
#[derive(Clone,Copy,PartialEq,Eq)]
pub(crate) enum KiCadFormat
{
    Board,
    Footprint,
}

impl KiCadFormat
{
    pub(crate) fn from_profile(profile: &Value) -> Option<Self>
    {
        match profile.as_str()
        {
            Some(BOARD_PROFILE) => Some(Self::Board),
            Some(FOOTPRINT_PROFILE) => Some(Self::Footprint),
            _ => None,
        }
    }

    pub(crate) fn profile(self) -> &'static str
    {
        match self
        {
            Self::Board => BOARD_PROFILE,
            Self::Footprint => FOOTPRINT_PROFILE,
        }
    }

    pub(crate) fn name(self) -> &'static str
    {
        match self
        {
            Self::Board => BOARD_FORMAT,
            Self::Footprint => FOOTPRINT_FORMAT,
        }
    }

    fn producer(self) -> &'static str
    {
        match self
        {
            Self::Board => BOARD_PRODUCER,
            Self::Footprint => FOOTPRINT_PRODUCER,
        }
    }
}
const INPUT_BYTES: usize = 1024 * 1024;
const MAX_SHAPES: usize = 128;
const MIN_FEATURE_MM: f64 = 1e-5;

impl Project
{
    /// @brief 형식과 선택을 검증한 뒤 등록한 스냅샷의 보드나 부품을 미리 본다.
    pub(crate) fn kicad_preview(&self, format: KiCadFormat, input: &Value) -> Result<Value>
    {
        let snapshot = self.board_snapshot(input)?;
        let document = self.frozen_source(&snapshot)?;
        preview(&document,&snapshot,format,&input["options"],input.get("view_layer_id"))
    }

    fn board_snapshot(&self, input: &Value) -> Result<Value>
    {
        let identity: Uuid = serde_json::from_value(input["snapshot"]["snapshot_id"].clone())?;
        let digest = input["snapshot"]["content_hash"].as_str().filter(|hash| crate::archive::valid_digest(hash))
            .ok_or(Error::Integrity("PCB 스냅샷의 정규 SHA-256이 필요합니다."))?;
        self.frozen_snapshot(identity,digest)
    }
}

fn review_hash(snapshot: &Value, format: KiCadFormat, options: &Value) -> Result<String>
{
    canonical_hash(&json!({"profile":format.profile(),"format":format.name(),"snapshot":snapshot,"options":options,
        "producer":format.producer(),"file_version":writer::FORMAT_VERSION}))
}

/// @brief 화면의 층 선택은 검토한 보드의 내용 해시에 영향을 주지 않는다.
fn preview(document: &Value, snapshot: &Value, format: KiCadFormat, options: &Value, layer: Option<&Value>) -> Result<Value>
{
    let mut result = json!({"project_id":document["project_id"],"revision_id":snapshot["revision_id"],"snapshot":snapshot,
        "profile":format.profile(),"format":format.name(),"options":options,"status":"preview_only","can_build":false,
        "review_hash":null,"pages":[],"issues":[]});
    match Board::read(document,snapshot).and_then(|board| match format {
        KiCadFormat::Board => Ok((board.preview(layer)?,writer::Model::read(&board))),
        KiCadFormat::Footprint =>
        {
            let selected = footprint::Selected::read(&board,options)?;
            Ok((selected.preview(&board,layer)?,writer::Model::read_footprint(&board,&selected)))
        }
    })
    {
        Ok((value,model)) =>
        {
            result.as_object_mut().expect("미리보기 응답이 객체여야 합니다.")
                .extend(value.as_object().expect("PCB 검토 결과가 객체여야 합니다.").clone());
            result["review_hash"] = json!(review_hash(snapshot,format,options)?);
            result["runtime_configured"] = json!(true);
            result["can_build"] = json!(model.is_ok());
            if let Err(error) = model
            {
                result["issues"] = json!([diagnostic(&error)]);
            }
            result["manufacturing_verified"] = json!(false);
            result["physics_verified"] = json!(false);
            result["notice"] = json!("고정 스냅샷의 출력 검토입니다. 제작 조건과 실측 정확도의 합격을 뜻하지 않습니다.");
        }
        Err(error) =>
        {
            result["issues"] = json!([diagnostic(&error)]);
        }
    }
    if canonical_bytes(&result)?.len() > RESPONSE_BYTES
    {
        return Err(Error::Resource("PCB 미리보기가 768 KiB 전송 상한을 초과했습니다."));
    }
    Ok(result)
}

/// @brief 봉인 원본과 해석형 경계를 한 좌표계에서 읽는다.
struct Board<'a>
{
    document: &'a Value,
    scene: Value,
    bounds: [f64; 4],
    outline: Vec<Edge>,
    conductors: Vec<&'a Value>,
    targets: BTreeMap<&'a str,String>,
    cutouts: Vec<Value>,
    holes: Vec<Value>,
    footprints: Vec<Value>,
    names: BTreeMap<String,String>,
    omissions: Vec<Value>,
}

impl<'a> Board<'a>
{
    /// @brief 적층과 실제 제조 원문을 검토할 수 있는 입력을 구성한다.
    fn read(document: &'a Value, snapshot: &Value) -> Result<Self>
    {
        Self::read_for(document,snapshot,None)
    }

    /// @brief CAM의 명시 층 순서와 KiCad의 구리 층 대응을 같은 원본에서 각각 계산한다.
    fn read_for(document: &'a Value, snapshot: &Value, cam_layers: Option<&[Value]>) -> Result<Self>
    {
        let scene = canvas_scene::canvas_scene(document)?;
        let (bounds,outline) = edges::outline(&scene["board"])?;
        let frame = &document["frames"]["board"];
        if !same_frame(document,&document["board"]) || frame["translation_si"] != json!([0.0,0.0,0.0])
            || frame["rotation"] != json!([[1.0,0.0,0.0],[0.0,1.0,0.0],[0.0,0.0,1.0]])
        {
            return Err(Error::Unsupported("KiCad 검토에는 항등 기판 좌표계가 필요합니다."));
        }
        let conductors = conductor_layers(document,cam_layers.is_none())?;
        let pcb = &document["pcb"];
        let cutouts = records(&document["board"]["cutouts"]).iter()
            .map(|row| opening(document,row,false)).collect::<Result<Vec<_>>>()?;
        let holes = records(&pcb["holes"]).iter()
            .map(|row| opening(document,row,true)).collect::<Result<Vec<_>>>()?;
        let footprints = records(&pcb["footprints"]).iter()
            .map(|row| footprint(document,row)).collect::<Result<Vec<_>>>()?;
        let geometry = records(&document["geometry"]);
        let shapes = records(&scene["shapes"]);
        let included = geometry.iter().filter(|row| row["include_in_export"] == true).collect::<Vec<_>>();
        if included.len()+cutouts.len()+holes.len() > MAX_SHAPES
        {
            return Err(Error::Resource("도체와 기계 절삭을 합한 PCB 형상이 128개를 초과했습니다."));
        }
        for source in included
        {
            if !same_frame(document,source)
            {
                return Err(Error::Unsupported("기판과 다른 좌표계의 도체를 KiCad 보드에 표시할 수 없습니다."));
            }
            let projected = shapes.iter().find(|shape| shape["id"] == source["id"])
                .ok_or(Error::Geometry("봉인 도체에 미정이거나 범위를 벗어난 치수가 있습니다."))?;
            if source["kind"] != "via"
            {
                edges::shape(projected)?;
            }
        }
        let mut names = canvas_scene::labels(geometry)?;
        for row in records(&document["board"]["cutouts"]).iter().chain(
            ["holes","footprints","artwork_layers","apertures","keepouts"].iter().flat_map(|key| records(&pcb[*key])))
        {
            names.insert(id(row)?.to_owned(),row["name"].as_str().unwrap_or_default().to_owned());
        }
        let artwork = records(&pcb["artwork_layers"]);
        let mut omissions = omissions(document,shapes);
        let targets = if let Some(order) = cam_layers
        {
            if holes.iter().any(|row| row["plating"]["state"] == "plated" && row["plating"]["thickness_mm"].is_null())
            {
                return Err(Error::Geometry("CAM에는 도금 홀의 실제 도금 두께가 필요합니다."));
            }
            omissions.extend(cam::omissions(pcb));
            cam::layer_targets(&conductors,artwork,order)?
        }
        else
        {
            layer_targets(&conductors,artwork)?
        };
        let input = json!({"source_semantics":document,"snapshot":snapshot,"shapes":shapes,"layers":document["stackup"],
            "names":names,"cutouts":cutouts,"holes":holes,"footprints":footprints,"omissions":omissions});
        if canonical_bytes(&input)?.len() > INPUT_BYTES
        {
            return Err(Error::Resource("PCB 교환 입력과 원문 사본이 1 MiB를 초과했습니다."));
        }
        Ok(Self {document,scene,bounds,outline,conductors,targets,cutouts,holes,footprints,names,omissions})
    }

    /// @brief 전체 보드와 단독 부품이 같은 허용 층과 기본 위쪽 구리를 사용한다.
    fn view_layer(&self, layer: Option<&Value>) -> Result<&Value>
    {
        if let Some(layer) = layer
        {
            let artwork = records(&self.document["pcb"]["artwork_layers"]);
            self.conductors.iter().copied().chain(artwork)
                .find(|row| &row["id"] == layer && self.targets.contains_key(row["id"].as_str().unwrap_or_default()))
                .ok_or(Error::Reference("미리볼 제조/도체층이 고정 입력에 없거나 사용 여부가 미정입니다."))
        }
        else
        {
            self.conductors.last().copied().or_else(|| records(&self.document["pcb"]["artwork_layers"]).iter().rev()
                .find(|row| row["use_state"] == "used"))
                .ok_or(Error::Geometry("PCB 교환에는 명시된 도체 또는 사용 제조층이 필요합니다."))
        }
    }

    fn layer_mapping(&self) -> Vec<Value>
    {
        let artwork = records(&self.document["pcb"]["artwork_layers"]);
        self.conductors.iter().copied().chain(artwork).map(|row| {
            let target = row["id"].as_str().and_then(|id| self.targets.get(id));
            json!({"id":row["id"],"name":row["name"],"role":row["role"],"side":row["side"],
                "state":row.get("use_state").map_or(json!("explicit_conductor"),Value::clone),
                "selected":target.is_some(),"target_label":target})
        }).collect()
    }

    /// @brief 실제 선택한 층과 사용 상태에 해당하는 보드 전체의 평면을 반환한다.
    fn preview(&self, layer: Option<&Value>) -> Result<Value>
    {
        self.preview_with(layer,true)
    }

    fn preview_with(&self, layer: Option<&Value>, kicad_lands: bool) -> Result<Value>
    {
        let selected = self.view_layer(layer)?;
        let geometry = records(&self.document["geometry"]);
        let shapes = records(&self.scene["shapes"]);
        let vias = via::read(self.document,geometry,shapes,&self.outline)?;
        let outer = remove(vec![self.outline.clone()],self.cutouts.iter().map(|row| boundary(&row["shape"],0.0)))?;
        let mut primitives = vec![self.path(&outer,&self.scene["board"]["id"],selected,&Value::Null,None)];
        if selected["role"] == "conductor"
        {
            self.copper(selected,&vias,kicad_lands,&mut primitives)?;
        }
        else
        {
            for row in records(&self.document["pcb"]["apertures"]).iter().filter(|row| row["artwork_layer_id"] == selected["id"])
            {
                let aperture = aperture(self.document,row)?;
                primitives.push(self.path(&boundary(&aperture,0.0)?,&row["id"],selected,&Value::Null,Some([125,182,160])));
            }
        }
        for row in &self.holes
        {
            primitives.push(self.path(&boundary(&row["shape"],0.0)?,&row["id"],selected,&Value::Null,None));
        }
        let label = format!("{} / 위에서 본 원본 좌표 / 1:1",selected["name"].as_str().unwrap_or_default());
        let page = preview_page(self.bounds,&label,primitives);
        Ok(json!({"pages":[page],"summary":{"project_name":self.document["metadata"]["name"],"page_count":1,
                "shape_count":geometry.iter().filter(|row| row["include_in_export"] == true).count(),
                "layer_count":records(&self.document["stackup"]).len()},
            "omissions":self.omissions,"pcb_preview":{"view_layer_id":selected["id"],"layers":self.layer_mapping(),
                "holes":self.holes,"cutouts":self.cutouts,"footprints":self.footprints,"names":self.names,
                "coordinate_policy":"world_mm_top_view_no_mirror","scale":1,
                "scope":"source_geometry_preview; recipient_refill_and_file_readback_not_yet_performed"}}))
    }

    /// @brief 원본 순서의 도체에 실제 가공 경계를 적용하고 관통 벽을 별도로 표시한다.
    fn copper(&self, selected: &Value, vias: &[via::Via<'_>], kicad_lands: bool, paths: &mut Vec<Value>) -> Result<()>
    {
        let geometry = records(&self.document["geometry"]);
        let shapes = records(&self.scene["shapes"]);
        let lands = if kicad_lands {through_lands(&self.holes,&self.footprints,geometry,shapes,&self.conductors)?} else {BTreeSet::new()};
        let machining = self.machining(&lands)?;
        for row in geometry.iter().filter(|row| row["include_in_export"] == true)
        {
            let loops = if row["kind"] == "via"
            {
                let Some(via) = vias.iter().find(|via| via.source["id"] == row["id"] && via.crosses(selected)) else
                {
                    continue;
                };
                via.loops().into_iter().map(<[Edge]>::to_vec).collect()
            }
            else if row["layer_id"] == selected["id"]
            {
                let shape = shapes.iter().find(|shape| shape["id"] == row["id"])
                    .ok_or(Error::Integrity("봉인 PCB 도체 경계가 없습니다."))?;
                machining.copper(shape,selected,vias)?
            }
            else
            {
                continue;
            };
            paths.push(self.path(&loops,&row["id"],selected,&row["net_id"],Some(COPPER)));
        }
        for (hole,shell) in &machining.shells
        {
            paths.push(self.path(shell,&hole["id"],selected,&hole["plating"]["net_id"],Some(COPPER)));
        }
        Ok(())
    }

    /// @brief 도금 벽과 관통 랜드의 완성 홀을 분리해 같은 가공 경계를 검토 및 발행에 제공한다.
    fn machining(&self, lands: &BTreeSet<&str>) -> Result<Machining<'_>>
    {
        let mut cuts = self.cutouts.iter().map(|row| boundary(&row["shape"],0.0)).collect::<Result<Vec<_>>>()?;
        let mut shells = Vec::new();
        for hole in &self.holes
        {
            let plating = &hole["plating"];
            let bore = boundary(&hole["shape"],0.0)?;
            if lands.contains(id(hole)?) || plating["state"] != "plated"
            {
                cuts.push(bore);
            }
            else
            {
                let offset = edges::positive(&plating["thickness_mm"])?;
                let outer = boundary(&hole["shape"],offset)?;
                let mut shell = outer.clone();
                shell.extend(bore);
                shells.push((hole,shell));
                cuts.push(outer);
            }
        }
        Ok(Machining {cuts,shells})
    }

    /// @brief 수신 측 좌표 변환과 분리한 원본 mm 경계 및 원본명을 표시한다.
    fn path(&self, loops: &[Vec<Edge>], identity: &Value, layer: &Value, net: &Value, fill: Option<[u8;3]>) -> Value
    {
        let loops = loops.iter().map(|edges| edges.iter().map(|edge| edge.paper([0.0,0.0],1.0,false))
            .collect::<Vec<_>>()).collect::<Vec<_>>();
        let name = identity.as_str().and_then(|id| self.names.get(id)).map_or("",String::as_str);
        json!({"kind":"path","loops":loops,"source_id":identity,"source_name":name,"layer_id":layer["id"],"net_id":net,
            "role":"geometry","stroke":INK,"stroke_width_mm":0.12,"fill":fill})
    }
}

/// @brief 위쪽이 Y 양수인 실제 mm와 선택한 내용으로 공통 검토 페이지를 만든다.
fn preview_page(bounds: [f64;4], label: &str, primitives: Vec<Value>) -> Value
{
    let [x,y,right,top] = bounds;
    let rect = [x,y,right-x,top-y];
    json!({"unit":"mm","width_mm":rect[2],"height_mm":rect[3],"view_box_mm":rect,"primitives":primitives,
        "viewports":[{"rect_mm":rect,"world_bounds_mm":bounds,"label":label,"dimensions":[],"primitives":[],
            "transform":{"scale":1,"x_mm":0,"y_mm":0,"mirror_x":false}}]})
}

struct Machining<'a>
{
    cuts: Vec<Vec<Vec<Edge>>>,
    shells: Vec<(&'a Value,Vec<Vec<Edge>>)>,
}

impl Machining<'_>
{
    /// @brief 선택 층에 실제로 있는 비아와 기계 경계를 동일 구리 외곽에서 절삭한다.
    fn copper(&self, shape: &Value, layer: &Value, vias: &[via::Via<'_>]) -> Result<Vec<Vec<Edge>>>
    {
        let drilled = via::drill(edges::shape(shape)?,vias,layer)?;
        remove(drilled,self.cuts.iter().cloned().map(Ok))
    }
}

/// @brief 유전체를 포함한 명시 적층만 사용하고 도체 층수는 KiCad 보드의 허용 범위로 검사한다.
fn conductor_layers(document: &Value, kicad: bool) -> Result<Vec<&Value>>
{
    let layers = records(&document["stackup"]);
    let mut ends = None::<f64>;
    let mut conductors = Vec::new();
    let mut dielectric = false;
    for layer in layers
    {
        let z = known(&quantity(document,&layer["z_min"],"length","mm")?)?;
        let thickness = edges::positive(&quantity(document,&layer["thickness"],"length","mm")?)?;
        let upper = z+thickness;
        if upper <= z || upper.abs() > 1e6
        {
            return Err(Error::Geometry("PCB 적층의 상부 높이를 유한 좌표로 표현할 수 없습니다."));
        }
        if let Some(end) = ends
        {
            let tolerance = 8.0*((end.abs().next_up()-end.abs()).max(z.abs().next_up()-z.abs()));
            let gap = z-end;
            if gap < -tolerance || gap > tolerance && gap < MIN_FEATURE_MM
            {
                return Err(Error::Geometry("PCB 적층이 겹치거나 층 사이 간격이 최소 형상 치수보다 작습니다."));
            }
        }
        ends = Some(upper);
        match layer["role"].as_str()
        {
            Some("conductor") => conductors.push(layer),
            Some("dielectric") => dielectric = true,
            _ => return Err(Error::Unsupported("명시 도체와 유전체 적층을 KiCad에서 지원합니다.")),
        }
    }
    if !dielectric
    {
        return Err(Error::Geometry("KiCad 기판에는 실제 위치와 두께를 입력한 유전체 층이 필요합니다."));
    }
    if kicad && (!(2..=32).contains(&conductors.len()) || !conductors.len().is_multiple_of(2))
    {
        return Err(Error::Unsupported("KiCad 교환은 짝수 2~32개 명시 구리층을 지원합니다."));
    }
    Ok(conductors)
}

/// @brief 실제 하부부터 쌓인 원본 층을 수신 문서의 위쪽부터 대응시킨다.
fn layer_targets<'a>(conductors: &[&'a Value], artwork: &'a [Value]) -> Result<BTreeMap<&'a str,String>>
{
    let bottom = conductors.len()-1;
    let mut targets = BTreeMap::new();
    for (index,layer) in conductors.iter().rev().enumerate()
    {
        let target = match index
        {
            0 => "F.Cu".to_owned(),
            index if index == bottom => "B.Cu".to_owned(),
            index => format!("In{index}.Cu"),
        };
        targets.insert(id(layer)?,target);
    }
    for row in artwork.iter().filter(|row| row["use_state"] == "used")
    {
        let side = if row["side"] == "top" {"F"} else {"B"};
        let role = if row["role"] == "solder_mask" {"Mask"} else {"Paste"};
        targets.insert(id(row)?,format!("{side}.{role}"));
    }
    Ok(targets)
}

/// @brief 제조 홀의 완성 치수와 공구 및 도금 원문을 서로 독립적으로 보존한다.
fn opening(document: &Value, source: &Value, hole: bool) -> Result<Value>
{
    if !same_frame(document,source)
    {
        return Err(Error::Unsupported("PCB 제조 홀과 절삭부는 기판 좌표계에 있어야 합니다."));
    }
    let shape = profile_shape(document,&source["shape"])?;
    boundary(&shape,0.0)?;
    let mut row = json!({"id":source["id"],"shape":shape,"surface_cut_ids":source["surface_cut_ids"]});
    if hole
    {
        let tool = quantity(document,&source["tool_diameter"],"length","mm")?;
        let mut plating = source["plating"].clone();
        let thickness = quantity(document,&plating["thickness"],"length","mm")?;
        plating.as_object_mut().ok_or(Error::Schema("제조 홀의 도금 상태가 필요합니다."))?.remove("thickness");
        if !matches!(plating["state"].as_str(),Some("plated" | "unplated"))
        {
            return Err(Error::Geometry("PCB 교환 전에 제조 홀의 도금 상태를 명시하십시오."));
        }
        if !tool.is_null()
        {
            edges::positive(&tool)?;
        }
        if !thickness.is_null()
        {
            edges::positive(&thickness)?;
        }
        plating["thickness_mm"] = thickness;
        row["tool_diameter_mm"] = tool;
        row["plating"] = plating;
    }
    Ok(row)
}

/// @brief 풋프린트 메타데이터의 결합이나 세계 좌표를 바꾸지 않는다.
fn footprint(document: &Value, source: &Value) -> Result<Value>
{
    let mut row = source.clone();
    let original = &source["placement"];
    row["placement"] = json!({"origin_mm":point(document,&original["origin"])?,
        "rotation_deg":quantity(document,&original["rotation"],"angle","deg")?,"side":original["side"]});
    if !source["placement_envelope"].is_null()
    {
        row["placement_envelope"] = profile_shape(document,&source["placement_envelope"])?;
    }
    Ok(row)
}

/// @brief 패드 기반 제조 개구는 설계한 비율과 여유값으로만 평가한다.
fn aperture(document: &Value, row: &Value) -> Result<Value>
{
    aperture_projection(document,row,false)
}

/// @brief 편집 화면에서는 치수가 미정인 패드 개구도 실제 위치와 함께 표시한다.
pub(in crate::project) fn aperture_preview(document: &Value, row: &Value) -> Result<Value>
{
    aperture_projection(document,row,true)
}

fn aperture_projection(document: &Value, row: &Value, allow_missing: bool) -> Result<Value>
{
    let config = &row["definition"];
    if config["mode"] == "explicit_shape"
    {
        return profile_shape(document,&config["shape"]);
    }
    let pad = records(&document["geometry"]).iter().find(|pad| pad["id"] == config["pad_id"])
        .ok_or(Error::Reference("제조 개구의 원본 패드를 찾을 수 없습니다."))?;
    let margin = quantity(document,&config["margin"],"length","mm")?;
    let ratio = quantity(document,&config["size_ratio"],"dimensionless","1")?;
    let size = point(document,&pad["size"])?;
    let dimension = |value: &Value| -> Result<Value> {
        if allow_missing && (value.is_null() || margin.is_null() || ratio.is_null())
        {
            return Ok(Value::Null);
        }
        let value = known(value)?*(1.0+known(&ratio)?)+2.0*known(&margin)?;
        if !value.is_finite() || value <= 0.0 || value > 1e6
        {
            return Err(Error::Geometry("패드 비율과 여유값에서 만든 개구는 양의 유한값이어야 합니다."));
        }
        Ok(json!(value))
    };
    let size = [dimension(&size[0])?,dimension(&size[1])?];
    let center = point(document,&pad["center"])?;
    if pad["pad_shape"] == "circle"
    {
        Ok(json!({"kind":"circle","center_mm":center,"diameter_mm":size[0]}))
    }
    else
    {
        Ok(json!({"kind":"rectangle","center_mm":center,"size_mm":size,
            "rotation_deg":quantity(document,&pad["rotation"],"angle","deg")?}))
    }
}

/// @brief 기계 원본과 제조 개구를 공통 길이/각도 단위로 투영한다.
pub(in crate::project) fn profile_shape(document: &Value, shape: &Value) -> Result<Value>
{
    let length = |key: &str| quantity(document,&shape[key],"length","mm");
    let rotation = || quantity(document,&shape["rotation"],"angle","deg");
    let centers = || point(document,&shape["center"]);
    let polygon = |raw: &Value| records(raw).iter().map(|p| point(document,p)).collect::<Result<Vec<_>>>();
    match shape["kind"].as_str()
    {
        Some("circle") => Ok(json!({"kind":"circle","center_mm":centers()?,"diameter_mm":length("diameter")?})),
        Some("capsule") => Ok(json!({"kind":"capsule","center_mm":centers()?,"rotation_deg":rotation()?,
            "finished_length_mm":length("finished_length")?,"finished_width_mm":length("finished_width")?})),
        Some("rectangle") => Ok(json!({"kind":"rectangle","center_mm":centers()?,"rotation_deg":rotation()?,
            "size_mm":point(document,&shape["size"])?})),
        Some("polygon") => Ok(json!({"kind":"polygon","outer_mm":polygon(&shape["outer"])?,
            "holes_mm":records(&shape["holes"]).iter().map(polygon).collect::<Result<Vec<_>>>()?})),
        _ => Err(Error::Unsupported("지원하지 않는 PCB 제조 경계입니다.")),
    }
}

/// @brief 완성 치수의 폐곡선을 만들고 도금 여유는 원형과 슬롯에만 적용한다.
pub(in crate::project) fn boundary(shape: &Value, offset: f64) -> Result<Vec<Vec<Edge>>>
{
    match shape["kind"].as_str()
    {
        Some("circle") =>
        {
            let center = edges::point(&shape["center_mm"])?;
            let radius = edges::positive(&shape["diameter_mm"])?/2.0+offset;
            Ok(vec![vec![edges::arc(center,radius,0.0,360.0)]])
        }
        Some("capsule") =>
        {
            let center = edges::point(&shape["center_mm"])?;
            let length = edges::positive(&shape["finished_length_mm"])?;
            let width = edges::positive(&shape["finished_width_mm"])?;
            if length-width < MIN_FEATURE_MM
            {
                return Err(Error::Geometry("슬롯 전체 길이는 폭보다 최소 형상 치수 이상 커야 합니다."));
            }
            let angle = known(&shape["rotation_deg"])?;
            let half = (length-width)/2.0;
            edges::shape(&json!({"kind":"line_path","start":edges::polar(center,half,angle+180.0),
                "end":edges::polar(center,half,angle),"width":width+2.0*offset}))
        }
        Some("rectangle") if offset == 0.0 => edges::shape(&json!({"kind":"pad","pad_shape":"rectangle",
            "center":shape["center_mm"],"size":shape["size_mm"],"rotation":shape["rotation_deg"]})),
        Some("polygon") if offset == 0.0 => edges::shape(&json!({"kind":"planar_region",
            "outer":shape["outer_mm"],"holes":shape["holes_mm"]})),
        _ => Err(Error::Unsupported("이 PCB 제조 경계의 도금 여유를 적용할 수 없습니다.")),
    }
}

/// @brief 도금 홀의 실제 모든 층 랜드와 소유자가 일치할 때만 관통 패드로 해석한다.
fn through_lands<'a>(holes: &'a [Value], footprints: &[Value], sources: &[Value], shapes: &[Value],
    layers: &[&Value]) -> Result<BTreeSet<&'a str>>
{
    let owners = footprints.iter().flat_map(|owner| records(&owner["members"]).iter().map(|member| {
        ((member["collection"].as_str().unwrap_or_default(),member["id"].as_str().unwrap_or_default()), &owner["id"])
    })).collect::<BTreeMap<_,_>>();
    let mut holes_with_lands = BTreeSet::new();
    let mut shared_pads = BTreeSet::new();
    for hole in holes
    {
        let metal = &hole["plating"];
        let pads = records(&metal["pad_ids"]);
        if hole["shape"]["kind"] != "circle" || metal["state"] != "plated" || pads.len() != layers.len()
        {
            continue;
        }
        let owner = owners.get(&("holes",id(hole)?));
        let center = edges::point(&hole["shape"]["center_mm"])?;
        let bore = edges::positive(&hole["shape"]["diameter_mm"])?;
        let mut matches = Vec::new();
        let mut covered = BTreeSet::new();
        for pad in pads
        {
            let Some(source) = sources.iter().find(|row| &row["id"] == pad && row["kind"] == "pad"
                && row["include_in_export"] == true && row["net_id"] == metal["net_id"]) else
            {
                continue;
            };
            if owners.get(&("geometry",id(source)?)) != owner
            {
                continue;
            }
            let shape = shapes.iter().find(|shape| shape["id"] == source["id"])
                .ok_or(Error::Integrity("도금 홀의 봉인 랜드가 없습니다."))?;
            let [x,y] = edges::point(&shape["center"])?;
            let [width,height] = edges::point(&shape["size"])?;
            if (x-center[0]).hypot(y-center[1]) >= 1e-9 || width.min(height) <= bore
                || !matches!(shape["pad_shape"].as_str(),Some("rectangle" | "circle"))
            {
                continue;
            }
            covered.insert(source["layer_id"].as_str().unwrap_or_default());
            matches.push(shape);
        }
        if matches.len() != layers.len() || !layers.iter().all(|layer| covered.contains(layer["id"].as_str().unwrap_or_default()))
        {
            continue;
        }
        let angles = matches.iter().filter(|pad| pad["pad_shape"] == "rectangle")
            .map(|pad| known(&pad["rotation"])).collect::<Result<Vec<_>>>()?;
        if let Some(angle) = angles.first()
        {
            if angles.iter().any(|value| ((value-angle+90.0).rem_euclid(180.0)-90.0).abs() > 1e-8)
            {
                continue;
            }
        }
        else if owner.is_some() && matches.iter().all(|shape| shape["size"] == matches[0]["size"])
        {
            continue;
        }
        for pad in pads
        {
            if !shared_pads.insert(pad.as_str().unwrap_or_default())
            {
                return Err(Error::Connectivity("둘 이상의 관통 홀이 같은 구리 패드를 참조합니다."));
            }
        }
        holes_with_lands.insert(id(hole)?);
    }
    Ok(holes_with_lands)
}

/// @brief 경계의 공백을 유지하며 동일한 해석형 차집합으로 가공한다.
fn remove(mut loops: Vec<Vec<Edge>>, cuts: impl Iterator<Item=Result<Vec<Vec<Edge>>>>) -> Result<Vec<Vec<Edge>>>
{
    for cutter in cuts
    {
        let cutter = cutter?;
        let [outer] = cutter.as_slice() else
        {
            return Err(Error::Geometry("기계 절삭에 내부 재료 섬을 지정할 수 없습니다."));
        };
        loops = super::curve_boolean::difference(&loops,outer)?;
        if loops.is_empty()
        {
            return Err(Error::Geometry("기계 절삭으로 PCB 재료 전체가 제거됩니다."));
        }
    }
    Ok(loops)
}

/// @brief 원본에서 제외한 항목과 이름을 정해진 사유로 표시한다.
fn omissions(document: &Value, shapes: &[Value]) -> Vec<Value>
{
    let physical = &document["extensions"]["rfad.physical_setup"];
    let candidates = records(&physical["surfaces"]).iter().chain(
        records(&physical["parts"]).iter().filter(|part| physical["active_scenario_id"] == part["scenario_id"]));
    let omitted = candidates.chain(records(&document["geometry"])).filter(|row| row["include_in_export"] == false).map(|row| {
        let shape = shapes.iter().find(|shape| shape["id"] == row["id"]);
        json!({"id":row["id"],"reason":"include_in_export=false","reason_label":"include_in_export=false",
            "name":row["name"],"name_state":shape.map_or("stored",|shape| shape["name_state"].as_str().unwrap_or("stored")),
            "label":shape.map_or(&row["name"],|shape| &shape["label"])})
    });
    let artwork = records(&document["pcb"]["artwork_layers"]).iter().filter_map(|row| {
        let (reason,label) = match row["use_state"].as_str()
        {
            Some("unknown") => ("artwork_use_state=unknown","제조 이미지 사용 여부 미정으로 파일에서 제외"),
            Some("not_used") => ("artwork_use_state=not_used","사용 안 함으로 명시한 제조 이미지 층"),
            _ => return None,
        };
        Some(json!({"id":row["id"],"reason":reason,"reason_label":label,"name":row["name"],"name_state":"stored","label":row["name"]}))
    });
    let ports = records(&document["ports"]).iter().map(|row| json!({"id":row["id"],"reason":"sidecar_only_rf_port",
        "reason_label":"RF 포트와 기준면 의미는 원문 sidecar에 보존","name":row["name"],"name_state":"stored","label":row["name"]}));
    omitted.chain(artwork).chain(ports).collect()
}

fn same_frame(document: &Value, row: &Value) -> bool
{
    row["frame_id"].is_string() && row["frame_id"] == document["frames"]["board"]["id"]
}

fn id(row: &Value) -> Result<&str>
{
    row["id"].as_str().ok_or(Error::Integrity("봉인 PCB 원본의 식별자가 필요합니다."))
}

fn records(value: &Value) -> &[Value]
{
    value.as_array().map_or(&[],Vec::as_slice)
}

fn point(document: &Value, value: &Value) -> Result<[Value;2]>
{
    Ok([quantity(document,&value[0],"length","mm")?,quantity(document,&value[1],"length","mm")?])
}

fn known(value: &Value) -> Result<f64>
{
    value.as_f64().ok_or(Error::Geometry("PCB 경계 또는 적층의 수량이 미정입니다."))
}

/// @brief 원본의 미정 수량은 null로 유지하고 실제 값만 단위를 환산한다.
fn quantity(document: &Value, value: &Value, dimension: &str, unit: &str) -> Result<Value>
{
    let value = value["parameter_id"].as_str().map_or(value,|id| &document["parameters"][id]["quantity"]);
    if value["dimension"] != dimension
    {
        return Err(Error::Unit("PCB 원본 수량의 물리 차원이 다릅니다."));
    }
    if value["value_si"].is_null()
    {
        return Ok(Value::Null);
    }
    let number = known(&value["value_si"])?/unit_scale(unit,dimension).expect("등록한 PCB 단위");
    if !number.is_finite() || dimension == "length" && number.abs() > 1e6
    {
        return Err(Error::Resource("PCB 투영의 유한 좌표 범위를 벗어났습니다."));
    }
    Ok(json!(number))
}

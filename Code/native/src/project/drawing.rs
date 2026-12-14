//! @brief 봉인된 설계로부터 실제 종이 밀리미터의 기술 도면을 미리 검토한다.

pub(super) mod annotations;
pub(super) mod edges;
pub(super) mod curve_boolean;
mod dimensions;
mod dxf;
mod dxf_reader;
mod pdf;
mod pdf_font;
mod pdf_reader;
mod svg;
mod svg_reader;
pub(super) mod mechanical;
mod via;
mod stackup;
mod publication;
mod reception;
pub(super) mod pcb_board;
#[cfg(test)]
mod title_tests;

use super::*;
use edges::{Edge, Point};
use crate::project::result_conditions::display_significant_number;

pub(crate) const DRAWING_PROFILE: &str = "rfad.exchange.drawing/0.1";
pub(crate) const DRAWING_BUILD_FORMATS: [&str;3] = ["svg","dxf","pdf"];
const RESPONSE_BYTES: usize = 768 * 1024;
const INK: [u8;3] = [35,48,64];
const BLUE: [u8;3] = [36,94,153];
const COPPER: [u8;3] = [238,178,84];

struct Paper
{
    width: f64,
    height: f64,
    scale: f64,
}

enum View
{
    Outline,
    Layer(Uuid),
    Detail {layer:Uuid,bounds:[f64;4],label:String},
    Stackup,
}

struct LayerView<'a>
{
    label: String,
    layer: Option<&'a Value>,
    substrate: bool,
    mirror: bool,
}

enum Legend<'a>
{
    Plane {board:&'a Value,outline:[f64;4],detail:bool},
    Section(Vec<String>),
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum DrawingFormat
{
    Svg,
    Dxf,
    Pdf,
}

impl DrawingFormat
{
    pub(super) fn parse(value: &Value) -> Option<Self>
    {
        match value.as_str()?
        {
            "svg" => Some(Self::Svg),
            "dxf" => Some(Self::Dxf),
            "pdf" => Some(Self::Pdf),
            _ => None,
        }
    }

    pub(super) fn name(self) -> &'static str
    {
        match self {Self::Svg => "svg",Self::Dxf => "dxf",Self::Pdf => "pdf"}
    }

    fn producer(self) -> &'static str
    {
        match self {Self::Svg => "tracewave-native-svg/0.1",Self::Dxf => "tracewave-native-dxf/0.1",Self::Pdf => "tracewave-native-pdf/0.1"}
    }

    fn media(self) -> &'static str
    {
        match self {Self::Svg => "image/svg+xml",Self::Dxf => "image/vnd.dxf",Self::Pdf => "application/pdf"}
    }

    fn page_file(self, index: usize) -> String
    {
        if self == Self::Pdf
        {
            return "drawing.pdf".to_owned();
        }
        format!("drawing-{:02}.{}",index+1,self.name())
    }

    fn file_count(self, pages: &[Value]) -> usize
    {
        if self == Self::Pdf {1} else {pages.len()}
    }

    fn write(self, pages: &[Value], index: usize, font: Option<&pdf_font::Font>) -> Result<Vec<u8>>
    {
        match self
        {
            Self::Svg => svg::write_page(&pages[index]),
            Self::Dxf => dxf::write_page(&pages[index]),
            Self::Pdf =>
            {
                let font = font.ok_or(Error::Integrity("검토한 PDF 글꼴이 없습니다."))?;
                pdf::write_pages(pages,&font.embed(pages)?)
            }
        }
    }

    fn read(self, raw: &[u8], pages: &[Value], index: usize, font: &Value) -> Result<Value>
    {
        match self
        {
            Self::Svg => svg_reader::read_page(raw,&pages[index]),
            Self::Dxf => dxf_reader::read_page(raw,&pages[index]),
            Self::Pdf => pdf_reader::read_pages(raw,pages,font),
        }
    }
}

impl Project
{
    /// @brief 공개 출력 요청의 등록 스냅샷을 검증하고 종이 배치 또는 차단 사유를 반환한다.
    pub(crate) fn drawing_preview(&self, input: &Value) -> Result<Value>
    {
        self.drawing_review(input).map(|(preview,_)| preview)
    }

    fn drawing_review(&self, input: &Value) -> Result<(Value,Option<pdf_font::Font>)>
    {
        let id: Uuid = serde_json::from_value(input["snapshot"]["snapshot_id"].clone())?;
        let hash = input["snapshot"]["content_hash"].as_str().filter(|hash| crate::archive::valid_digest(hash))
            .ok_or(Error::Integrity("도면 스냅샷의 정규 SHA-256이 필요합니다."))?;
        validate_options(&input["options"],&input["format"])?;
        let snapshot = self.frozen_snapshot(id,hash)?;
        let document = self.frozen_source(&snapshot)?;
        drawing_preview(&document,&snapshot,input)
    }
}

fn drawing_preview(document: &Value, snapshot: &Value, input: &Value) -> Result<(Value,Option<pdf_font::Font>)>
{
    let options = &input["options"];
    let mut font_resource = None;
    let mut result = json!({"project_id":document["project_id"],"revision_id":snapshot["revision_id"],"snapshot":snapshot,
        "profile":DRAWING_PROFILE,"status":"preview_only","format":input["format"],"options":options,"can_build":false,
        "review_hash":null,"pages":[],"issues":[]});
    match create_layout(document,snapshot,input)
    {
        Ok((pages,shape_count,omissions)) =>
        {
            let format = DrawingFormat::parse(&input["format"]);
            let mut supported = format.is_some();
            if format == Some(DrawingFormat::Pdf)
            {
                match pdf_font::Font::load().and_then(|font| {font.check_text(&pages)?; Ok(font)})
                {
                    Ok(font) =>
                    {
                        result["font"] = font.identity();
                        font_resource = Some(font);
                    }
                    Err(error) =>
                    {
                        supported = false;
                        result["issues"] = json!([diagnostic(&error)]);
                    }
                }
            }
            result["can_build"] = json!(supported);
            result["runtime_configured"] = json!(supported);
            result["summary"] = json!({"project_name":document["metadata"]["name"],"page_count":pages.len(),
                "shape_count":shape_count,"layer_count":rows(&document["stackup"])?.len()});
            if let Some(review) = pages.iter().find_map(|page| page.get("annotation_review"))
            {
                result["annotation_review"] = review.clone();
            }
            result["pages"] = json!(pages);
            result["review_hash"] = json!(review_digest(snapshot,input,&result["pages"],&result["font"])?);
            result["omissions"] = json!(omissions);
            if format.is_none()
            {
                result["issues"] = json!([diagnostic(&Error::Unsupported("선택한 기술 도면 파일의 형식은 아직 게시할 수 없습니다."))]);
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
        return Err(Error::Resource("기술 도면 응답이 768 KiB 전송 상한을 초과했습니다."));
    }
    Ok((result,font_resource))
}

fn review_digest(snapshot: &Value, input: &Value, pages: &Value, font: &Value) -> Result<String>
{
    let mut value = json!({"profile":DRAWING_PROFILE,"snapshot":snapshot["content_hash"],"format":input["format"],
        "producer":DrawingFormat::parse(&input["format"]).map(DrawingFormat::producer),"options":input["options"],"pages":pages});
    if input["format"] == "pdf"
    {
        value["font"] = font.clone();
    }
    canonical_hash(&value)
}

fn create_layout(document: &Value, snapshot: &Value, input: &Value) -> Result<(Vec<Value>,usize,Vec<Value>)>
{
    let options = &input["options"];
    let (paper,views) = drawing_options(options)?;
    let annotations = annotations::Settings::read(options)?;
    let requested = rows(&options["views"])?;
    let scene = super::canvas_scene::canvas_scene(document)?;
    let (bounds,outline) = edges::outline(&scene["board"])?;
    let mechanical = mechanical::Mechanical::read(document)?;
    let outer_boundaries = mechanical.apply(vec![outline.clone()],true)?;
    let outer_paths = outer_boundaries.iter().map(Vec::as_slice).collect::<Vec<_>>();
    let geometry = rows(&document["geometry"])?;
    let shapes = rows(&scene["shapes"])?;
    let vias = if annotations.is_some() || views.iter().any(|view| !matches!(view,View::Outline))
    {
        via::read(document,geometry,shapes,&outline)?
    }
    else
    {
        Vec::new()
    };
    let frame = &document["frames"]["board"]["id"];
    let board_id = &scene["board"]["id"];
    let mut pages = Vec::new();
    for (view,requested) in views.into_iter().zip(requested)
    {
        let outline_only = matches!(view,View::Outline);
        if matches!(view,View::Stackup)
        {
            pages.extend(stackup::layout(&paper,document,options,bounds,&outline,geometry,shapes,&mechanical,&vias)?);
            continue;
        }
        let mut layer = resolve_view(document,&view)?;
        let (page_bounds,detail) = if let View::Detail {bounds,label,..} = view
        {
            layer.label = format!("{label} / 명시 영역 상세 / {}",layer.label);
            (bounds,true)
        }
        else
        {
            (bounds,false)
        };
        let transform = SheetTransform::fit(&paper,page_bounds,layer.mirror)?;
        let mut paths = vec![path(&outer_paths,board_id,&Value::Null,&Value::Null,None,"",&transform)];
        let mut dimensions = Vec::new();
        if let Some(layer_source) = layer.layer
        {
            let identity = &layer_source["id"];
            if layer.substrate
            {
                let board = mechanical.apply(via::drill(vec![outline.clone()],&vias,layer_source)?,false)?;
                let slices = board.iter().map(Vec::as_slice).collect::<Vec<_>>();
                paths.push(path(&slices,board_id,identity,&Value::Null,Some([214,233,218]),"",&transform));
            }
            for source in geometry.iter().filter(|row| row["include_in_export"] == true && row["role"] != "keepout")
            {
                if source["kind"] == "via"
                {
                    if options["dimensions"] == true
                        && let Some(via) = vias.iter().find(|via| via.source["id"] == source["id"] && via.crosses(layer_source))
                    {
                        dimensions.extend(dimensions::rows(document,source,via.shape)?);
                    }
                    continue;
                }
                if &source["layer_id"] != identity
                {
                    continue;
                }
                if &source["frame_id"] != frame
                {
                    return Err(Error::Unsupported("기판과 다른 좌표계의 도체를 도면에 표시할 수 없습니다."));
                }
                let shape = shapes.iter().find(|row| row["id"] == source["id"])
                    .ok_or(Error::Geometry("선택 층에 치수가 미정이거나 범위를 벗어난 도형이 있습니다."))?;
                let loops = mechanical.apply(via::drill(edges::shape(shape)?,&vias,layer_source)?,false)?;
                let slices = loops.iter().map(Vec::as_slice).collect::<Vec<_>>();
                let name = shape["label"].as_str().unwrap_or_default();
                paths.push(path(&slices,&source["id"],&source["layer_id"],&source["net_id"],Some(COPPER),name,&transform));
                if options["dimensions"] == true
                {
                    dimensions.extend(dimensions::rows(document,source,shape)?);
                }
            }
            for via in vias.iter().filter(|via| via.crosses(layer_source))
            {
                paths.push(path(&via.loops(),&via.source["id"],identity,&via.source["net_id"],Some(COPPER),via.name(),&transform));
            }
            for hole in mechanical.plated()
            {
                paths.push(path(&hole.loops,hole.id,identity,hole.net,Some(COPPER),hole.name,&transform));
            }
        }
        let annotate = annotations.as_ref().filter(|settings| &settings.view == requested);
        if options["dimensions"] == true
        {
            if outline_only && annotate.is_some()
            {
                for via in &vias
                {
                    dimensions.extend(dimensions::rows(document,via.source,via.shape)?);
                }
            }
            dimensions.extend(mechanical.dimensions(document,outline_only && annotate.is_none())?);
        }
        if detail
        {
            let rectangle = json!(transform.clipping_rectangle(page_bounds));
            for geometry in &mut paths
            {
                geometry["clip_rect_mm"] = rectangle.clone();
            }
        }
        let annotations = annotate.map(|settings| {
            annotations::evaluate(document,&scene["board"],shapes,page_bounds,&paths,&dimensions,&mechanical,&vias,settings)
                .map(|evaluation| (settings,evaluation))
        }).transpose()?;
        pages.extend(paper_pages(&paper,page_bounds,&layer.label,&transform,options,
            Legend::Plane {board:&scene["board"],outline:bounds,detail},paths,dimensions,annotations)?);
    }
    title_pages(&mut pages,document,snapshot,&paper,options)?;
    if pages.len() > 32 || pages.iter().map(|page| page["primitives"].as_array().map_or(0,Vec::len)).sum::<usize>() > 12_000
    {
        return Err(Error::Resource("도면 쪽 또는 도면 벡터가 저장 상한을 초과했습니다."));
    }
    let shape_count = geometry.iter().filter(|row| row["include_in_export"] == true && row["role"] != "keepout").count();
    Ok((pages,shape_count,export_omissions(document,geometry,shapes)))
}

fn validate_options(options: &Value, format: &Value) -> Result<()>
{
    let object = options.as_object().ok_or(Error::Schema("기술 도면의 출력 옵션이 필요합니다."))?;
    let fields = ["mode","sheet","orientation","scale","views","dimensions","notes"];
    if fields.iter().any(|field| !object.contains_key(*field))
        || object.keys().any(|key| !fields.contains(&key.as_str()) && key != "annotations")
        || options["dimensions"].as_bool().is_none() || options["notes"].as_bool().is_none()
    {
        return Err(Error::Schema("기술 도면의 필수 옵션과 치수·주석 포함 여부가 필요합니다."));
    }
    if !matches!(format.as_str(),Some("svg" | "pdf" | "dxf")) || !matches!(options["mode"].as_str(),Some("drawing" | "fabrication_geometry"))
        || !matches!(options["sheet"].as_str(),Some("A4" | "A3")) || !matches!(options["orientation"].as_str(),Some("landscape" | "portrait"))
    {
        return Err(Error::Unsupported("기술 도면의 형식, 용지, 방향과 모드를 명시하십시오."));
    }
    if !options["scale"].as_f64().is_some_and(|scale| (0.01..=100.0).contains(&scale))
    {
        return Err(Error::Schema("기술 도면의 축척은 0.01~100이어야 합니다."));
    }
    let views = options["views"].as_array().filter(|views| (1..=8).contains(&views.len()))
        .ok_or(Error::Resource("기술 도면 뷰는 1~8개입니다."))?;
    for view in views
    {
        let kind = view["kind"].as_str().ok_or(Error::Schema("도면 뷰의 종류가 필요합니다."))?;
        let required: &[&str] = match kind
        {
            "outline" | "stackup" => &["kind"],
            "layer" => &["kind","layer_id"],
            "detail" => &["kind","layer_id","bounds_mm","label"],
            _ => return Err(Error::Unsupported("지원하지 않는 도면 뷰입니다.")),
        };
        if !view.as_object().is_some_and(|fields| fields.len() == required.len() && required.iter().all(|field| fields.contains_key(*field)))
        {
            return Err(Error::Schema("도면 뷰의 입력 필드가 유효하지 않습니다."));
        }
        if matches!(kind,"layer" | "detail")
        {
            let identity: Uuid = serde_json::from_value(view["layer_id"].clone())?;
            if view["layer_id"].as_str() != Some(identity.to_string().as_str())
            {
                return Err(Error::Schema("도면 층의 정규 식별자가 필요합니다."));
            }
        }
        if kind == "detail"
        {
            let bounds = view["bounds_mm"].as_array().filter(|points| points.len() == 4)
                .ok_or(Error::Schema("상세 뷰의 유한한 범위 네 값이 필요합니다."))?;
            let finite = bounds.iter().map(edges::number).collect::<Result<Vec<_>>>().map_err(|_| Error::Schema("상세 뷰의 범위가 유한하지 않습니다."))?;
            if finite[0] >= finite[2] || finite[1] >= finite[3] || !view["label"].as_str().is_some_and(|name| (1..=120).contains(&name.chars().count()))
            {
                return Err(Error::Schema("상세 뷰의 유한한 범위와 이름이 필요합니다."));
            }
        }
    }
    if options["mode"] == "fabrication_geometry" && (format == "pdf" || options["scale"] != 1.0 || options["dimensions"] == true
        || options["notes"] == true || views.len() != 1 || !matches!(views[0]["kind"].as_str(),Some("outline" | "layer")))
    {
        return Err(Error::Unsupported("제조 기하는 주석을 제외한 단일 층 또는 외곽의 1:1 SVG와 DXF를 지원합니다."));
    }
    annotations::Settings::read(options)?;
    Ok(())
}

fn drawing_options(options: &Value) -> Result<(Paper,Vec<View>)>
{
    if options["mode"] != "drawing"
    {
        return Err(Error::Unsupported("현재 미리보기는 표준 기술 도면의 평면 및 기본 연관 치수를 지원합니다."));
    }
    let (short,long) = match options["sheet"].as_str()
    {
        Some("A4") => (210.0,297.0),
        Some("A3") => (297.0,420.0),
        _ => return Err(Error::Unsupported("기술 도면의 용지는 A4 또는 A3여야 합니다.")),
    };
    let (width,height) = match options["orientation"].as_str()
    {
        Some("landscape") => (long,short),
        Some("portrait") => (short,long),
        _ => return Err(Error::Unsupported("기술 도면의 방향을 명시하십시오.")),
    };
    let scale = options["scale"].as_f64().filter(|scale| (0.01..=100.0).contains(scale))
        .ok_or(Error::Schema("기술 도면의 축척은 0.01~100이어야 합니다."))?;
    let views = rows(&options["views"])?;
    if !(1..=8).contains(&views.len())
    {
        return Err(Error::Resource("기술 도면 뷰는 1~8개입니다."));
    }
    let views = views.iter().map(|row| match row["kind"].as_str() {
        Some("outline") if row.as_object().is_some_and(|values| values.len() == 1) => Ok(View::Outline),
        Some("layer") if row.as_object().is_some_and(|values| values.len() == 2) =>
            Ok(View::Layer(serde_json::from_value(row["layer_id"].clone())?)),
        Some("stackup") => Ok(View::Stackup),
        Some("detail") => Ok(View::Detail {layer:serde_json::from_value(row["layer_id"].clone())?,
            bounds:serde_json::from_value(row["bounds_mm"].clone())?,
            label:row["label"].as_str().ok_or(Error::Schema("상세 범위의 이름이 필요합니다."))?.to_owned()}),
        _ => Err(Error::Schema("기술 도면의 외형 또는 소유 층 뷰를 명시하십시오.")),
    }).collect::<Result<_>>()?;
    Ok((Paper {width,height,scale},views))
}

fn resolve_view<'a>(document: &'a Value, view: &View) -> Result<LayerView<'a>>
{
    let layer_id = match view
    {
        View::Layer(id) | View::Detail {layer:id,..} => id,
        _ => return Ok(LayerView {label:"기판 외형".to_owned(),layer:None,substrate:false,mirror:false}),
    };
    let identity = json!(layer_id);
    let layers = rows(&document["stackup"])?;
    let layer = layers.iter().find(|layer| layer["id"] == identity)
        .ok_or(Error::Schema("선택한 도면 층이 스냅샷에 없습니다."))?;
    let name = layer["name"].as_str().ok_or(Error::Integrity("도면의 고정 층 이름이 없습니다."))?;
    let conductors = layers.iter().filter(|row| row["role"] == "conductor").map(|row| {
        let z = crate::inspection::length_mm(document,&row["z_min"])?.ok_or(Error::Geometry("도체층의 원래 높이가 미정입니다."))?;
        Ok((row,z))
    }).collect::<Result<Vec<_>>>()?;
    let mirror = conductors.len() > 1 && conductors.iter().min_by(|a,b| a.1.total_cmp(&b.1))
        .is_some_and(|(row,_)| row["id"] == identity);
    let direction = if mirror {"뒤면에서 봄 / X 반전"} else {"위에서 봄"};
    Ok(LayerView {label:format!("{name} / {direction}"),layer:Some(layer),substrate:layer["role"] == "dielectric",mirror})
}

struct SheetTransform
{
    rect: [f64;4],
    center: Point,
    scale: f64,
    mirror: bool,
}

impl SheetTransform
{
    fn fit(paper: &Paper, [left,bottom,right,top]: [f64;4], mirror: bool) -> Result<Self>
    {
        let rect = [12.0,54.0,paper.width-96.0,paper.height-76.0];
        let scale = paper.scale;
        if right <= left || top <= bottom
        {
            return Err(Error::Geometry("도면 영역의 폭과 높이는 양수여야 합니다."));
        }
        if (right-left)*scale > rect[2]-8.0 || (top-bottom)*scale > rect[3]-8.0
        {
            return Err(Error::Resource("지정 축척에서 형상이 용지를 벗어납니다. 용지 또는 축척을 바꾸십시오."));
        }
        if 50.0*scale > rect[2]-12.0
        {
            return Err(Error::Resource("50 mm 축척 막대가 용지를 벗어납니다. 용지 또는 축척을 바꾸십시오."));
        }
        let side = if mirror {-1.0} else {1.0};
        let center = [rect[0]+rect[2]/2.0-side*scale*(left+right)/2.0,rect[1]+rect[3]/2.0-scale*(bottom+top)/2.0];
        Ok(Self {rect,center,scale,mirror})
    }

    fn point(&self, [x,y]: Point) -> Point
    {
        let side = if self.mirror {-1.0} else {1.0};
        [self.center[0]+side*self.scale*x,self.center[1]+self.scale*y]
    }

    /// @brief 반전된 뒷면에서도 실제 축척의 왼쪽 아래 자르기 영역을 반환한다.
    fn clipping_rectangle(&self, [left,bottom,right,top]: [f64;4]) -> [f64;4]
    {
        let [x,y] = self.point([if self.mirror {right} else {left},bottom]);
        [x,y,(right-left)*self.scale,(top-bottom)*self.scale]
    }
}

fn path(loops: &[&[Edge]], source: &Value, layer: &Value, net: &Value, fill: Option<[u8;3]>, name: &str, transform: &SheetTransform) -> Value
{
    let loops = loops.iter().map(|edges| edges.iter().map(|edge| edge.paper(transform.center,transform.scale,transform.mirror))
        .collect::<Vec<_>>()).collect::<Vec<_>>();
    json!({"kind":"path","loops":loops,"closed":true,"fill_rule":"evenodd","source_id":source,"layer_id":layer,"net_id":net,
        "stroke":INK,"stroke_width_mm":0.12,"fill":fill,"role":"geometry","source_name":name})
}

fn rows(value: &Value) -> Result<&[Value]>
{
    value.as_array().map(Vec::as_slice).ok_or(Error::Schema("기술 도면의 원래 목록이 유효하지 않습니다."))
}

fn export_omissions(document: &Value, geometry: &[Value], shapes: &[Value]) -> Vec<Value>
{
    let setup = &document["extensions"]["rfad.physical_setup"];
    let active = &setup["active_scenario_id"];
    let surfaces = setup["surfaces"].as_array().into_iter().flatten();
    let parts = setup["parts"].as_array().into_iter().flatten().filter(|part| !active.is_null() && &part["scenario_id"] == active);
    let physical = surfaces.chain(parts).filter(|row| row["include_in_export"] == false).map(|row| {
        json!({"id":row["id"],"reason":"include_in_export=false","reason_label":"include_in_export=false",
            "name":row["name"],"name_state":"stored","label":row["name"]})
    });
    physical.chain(geometry.iter().filter_map(|row| {
        let reason = if row["include_in_export"] != true {"include_in_export=false"}
            else if row["role"] == "keepout" {"sidecar_only_keepout_rule"}
            else {return None;};
        let shape = shapes.iter().find(|shape| shape["id"] == row["id"]);
        Some(json!({"id":row["id"],"reason":reason,"reason_label":reason,"name":row["name"],
            "name_state":shape.map_or("unresolved",|shape| shape["name_state"].as_str().unwrap_or("unresolved")),
            "label":shape.map_or("원본 항목 (이름 확인 불가)",|shape| shape["label"].as_str().unwrap_or("원본 항목 (이름 확인 불가)"))}))
    })).collect()
}

/// @brief 보존한 원본을 읽어 사용자가 제외한 항목의 당시 이름과 사유를 반환한다.
pub(super) fn drawing_omissions(document: &Value) -> Result<Vec<Value>>
{
    let scene = super::canvas_scene::canvas_scene(document)?;
    Ok(export_omissions(document,rows(&document["geometry"])?,rows(&scene["shapes"])?))
}

/// @brief 출력 문맥의 도면에서 확인할 수 있는 모델 치수와 기준 홀을 조회한다.
pub(super) fn drawing_annotation_catalog(document: &Value) -> Result<Value>
{
    let mut datums = Vec::new();
    let mut values = Vec::new();
    if document["board"].is_null()
    {
        return Ok(json!({"datums":datums,"model_dimensions":values}));
    }
    let scene = super::canvas_scene::canvas_scene(document)?;
    let shapes = rows(&scene["shapes"])?;
    let geometry = rows(&document["geometry"])?;
    let layers = rows(&document["stackup"])?;
    for source in geometry.iter().filter(|row| row["include_in_export"] == true)
    {
        let Some(shape) = shapes.iter().find(|row| row["id"] == source["id"]) else
        {
            continue;
        };
        let name = shape["label"].as_str().unwrap_or_default();
        if shape["kind"] == "via"
            && edges::point(&shape["center"]).is_ok()
        {
            datums.push(json!({"id":source["id"],"name":name}));
        }
        let Ok(dimensions) = dimensions::rows(document,source,shape) else
        {
            continue;
        };
        let views = if shape["kind"] == "via"
        {
            let first = layers.iter().position(|layer| layer["id"] == source["layer_id"]);
            let last = layers.iter().position(|layer| layer["id"] == source["end_layer_id"]);
            json!(first.zip(last).map_or_else(Vec::new,|(a,b)| {
                layers[a.min(b)..=a.max(b)].iter().map(|layer| &layer["id"]).collect::<Vec<_>>()
            }))
        }
        else
        {
            json!([source["layer_id"]])
        };
        values.extend(catalog_dimensions(dimensions,name,&views));
    }
    for hole in document["pcb"]["holes"].as_array().into_iter().flatten().filter(|hole| {
        hole["frame_id"] == document["board"]["frame_id"] && hole["shape"]["center"].as_array().is_some_and(|center| {
            center.len() == 2 && center.iter().all(|coordinate| crate::inspection::length_mm(document,coordinate).is_ok_and(|value| value.is_some()))
        })
    })
    {
        datums.push(json!({"id":hole["id"],"name":hole["name"]}));
    }
    if let Ok(mechanical) = mechanical::Mechanical::read(document)
        && let Ok(dimensions) = mechanical.dimensions(document,false)
    {
        let views = json!(std::iter::once(json!("outline")).chain(layers.iter().filter(|layer| layer["role"] == "conductor")
            .map(|layer| layer["id"].clone())).collect::<Vec<_>>());
        for source in mechanical::sources(document)
        {
            let dimensions = dimensions.iter().filter(|row| row["source_id"] == source["id"]).cloned();
            values.extend(catalog_dimensions(dimensions,source["name"].as_str().unwrap_or_default(),&views));
        }
    }
    datums.sort_by(|a,b| (a["name"].as_str(),a["id"].as_str()).cmp(&(b["name"].as_str(),b["id"].as_str())));
    Ok(json!({"datums":datums,"model_dimensions":values}))
}

fn catalog_dimensions(dimensions: impl IntoIterator<Item=Value>, name: &str, views: &Value) -> impl Iterator<Item=Value>
{
    let prefix = format!("{name} / ");
    dimensions.into_iter().map(move |row| {
        let label = row["text"].as_str().and_then(|text| text.strip_prefix(&prefix))
            .and_then(|text| text.rsplit_once(": ").map(|(label,_)| label)).unwrap_or_default();
        json!({"source_id":row["source_id"],"key":row["dimension_key"],"name":name,"label":label,
            "value":row["value"],"unit":row["unit"],"views":views})
    })
}

fn diagnostic(error: &Error) -> Value
{
    let message = error.to_string();
    let (code,detail) = message.split_once(' ').unwrap_or(("E_IO",message.as_str()));
    json!({"code":code,"message_ko":detail,"severity":"blocking","field_paths":[],"entity_ids":[],"details":{},
        "recoverable":true,"suggested_actions":[]})
}

fn paper_pages(paper: &Paper, bounds: [f64;4], label: &str, transform: &SheetTransform, options: &Value,
    legend: Legend<'_>, mut primitives: Vec<Value>, mut dimensions: Vec<Value>,
    mut annotations: Option<(&annotations::Settings,annotations::Evaluation)>) -> Result<Vec<Value>>
{
    let [w,h] = [paper.width,paper.height];
    primitives.extend([text(12.0,h-13.0,label,4.0,"left"),
        rule([12.0,h-18.0],[w-12.0,h-18.0],BLUE,0.18),
        rule([w-78.0,54.0],[w-78.0,h-22.0],[177,187,199],0.18)]);
    let bar_end = 16.0+50.0*paper.scale;
    primitives.extend([rule([16.0,48.0],[bar_end,48.0],INK,0.35),
        rule([16.0,46.5],[16.0,49.5],INK,0.18),rule([bar_end,46.5],[bar_end,49.5],INK,0.18),
        text(16.0,42.0,"50 mm / 모델 길이",2.8,"left"),
        text(w-74.0,h-27.0,if annotations.is_some() {"참조 치수"} else {"연관 치수 / 원본 값"},3.2,"left")]);
    let side = if transform.mirror {-1.0} else {1.0};
    let section = matches!(legend,Legend::Section(_));
    let dimension_lines = matches!(legend,Legend::Plane {detail:false,..});
    let ax = 20.0;
    let ay = h-32.0;
    primitives.extend([rule([ax,ay],[ax+9.0*side,ay],BLUE,0.18),rule([ax,ay],[ax,ay+7.0],BLUE,0.18),
        text(ax+10.0*side,ay-1.0,"+X",2.5,"left"),text(ax-2.0,ay+8.0,if section {"+Z"} else {"+Y"},2.5,"left")]);
    let mut notes = Vec::new();
    let mut dimension_placements = None;
    if let Some((settings,evaluated)) = &mut annotations
    {
        if let Some(placement) = &settings.placement
        {
            let circle = matches!(&legend, Legend::Plane { board, detail: false, .. } if board["kind"] == "circle");
            let (aligned,positions) = annotations::aligned_layout(&mut primitives,evaluated,settings,placement,
                transform,bounds,circle)?;
            notes = aligned;
            dimension_placements = Some(positions);
        }
        else
        {
            notes = annotations::reference_layout(&mut primitives,evaluated,settings,transform,bounds)?;
        }
        dimensions = std::mem::take(&mut evaluated.dimensions);
    }
    else if options["dimensions"] == true
    {
        match legend
        {
            Legend::Plane {board,outline,..} =>
            {
                let [x0,y0,x1,y1] = outline;
                notes.push(format!("외형 X 범위: {} mm",display_significant_number(x1-x0,9)));
                notes.push(format!("외형 Y 범위: {} mm",display_significant_number(y1-y0,9)));
                if board["kind"] == "circle"
                {
                    notes.push(format!("기판 반지름: {} mm",display_significant_number(edges::number(&board["radius"])?,9)));
                }
            }
            Legend::Section(rows) => notes.extend(rows),
        }
        notes.extend(dimensions.iter().filter_map(|row| row["text"].as_str().map(str::to_owned)));
    }
    else
    {
        notes.push("치수 주석 끔".to_owned());
    }
    let lines = notes.iter().flat_map(|line| wrap(line,63.0,2.8)).collect::<Vec<_>>();
    let capacity = ((h-90.0)/4.4).floor().max(1.0) as usize;
    for (index,line) in lines.iter().take(capacity).enumerate()
    {
        primitives.push(text(w-74.0,h-34.0-index as f64*4.4,line,2.8,"left"));
    }
    if dimension_lines && annotations.is_none() && let Some(row) = dimensions.iter().find(|row| dimension_anchors(row,transform).is_some())
        && let Some([a,b]) = dimension_anchors(row,transform)
    {
        let start = [a[0],a[1]+3.0];
        let end = [b[0],b[1]+3.0];
        primitives.extend([rule(a,start,BLUE,0.18),rule(b,end,BLUE,0.18),rule(start,end,BLUE,0.18)]);
        let value = display_significant_number(edges::number(&row["value"])?,9);
        let mut mark = text((start[0]+end[0])/2.0,start[1].max(end[1])+1.5,&format!("{value} mm"),2.5,"center");
        mark["source_id"] = row["source_id"].clone();
        mark["dimension_key"] = row["dimension_key"].clone();
        primitives.push(mark);
    }
    let viewport = json!({"rect_mm":transform.rect,"world_bounds_mm":bounds,"label":label,
        "transform":{"scale":transform.scale,"x_mm":transform.center[0],"y_mm":transform.center[1],"mirror_x":transform.mirror},
        "dimensions":dimensions,"primitives":[]});
    let mut pages = vec![page(w,h,vec![viewport],primitives)];
    if let Some((_,evaluated)) = &annotations
    {
        pages[0]["annotation_review"] = evaluated.report.clone();
    }
    if let Some(placements) = dimension_placements
    {
        pages[0]["dimension_placements"] = placements;
    }
    for lines in lines.get(capacity..).unwrap_or_default().chunks(capacity)
    {
        let heading = format!("{label} / 연관 치수 계속");
        let mut primitives = vec![text(12.0,h-13.0,&heading,4.0,"left")];
        primitives.extend(lines.iter().enumerate().map(|(index,line)| text(14.0,h-30.0-index as f64*4.4,line,2.8,"left")));
        pages.push(page(w,h,Vec::new(),primitives));
    }
    if let Some((settings,evaluated)) = annotations
        && settings.hole_table
    {
        pages.extend(annotations::hole_table_pages(paper,&evaluated));
    }
    Ok(pages)
}

fn dimension_anchors(row: &Value, transform: &SheetTransform) -> Option<[Point;2]>
{
    let anchors = row["anchors_mm"].as_array()?;
    if anchors.len() != 2 || row["unit"] != "mm" || row["value"].is_null()
    {
        return None;
    }
    let points = [transform.point(edges::point(&anchors[0]).ok()?),transform.point(edges::point(&anchors[1]).ok()?)];
    let [x,y,w,h] = transform.rect;
    points.iter().all(|[a,b]| (x..=x+w).contains(a) && (y..=y+h).contains(b)).then_some(points)
}

fn page(width: f64, height: f64, viewports: Vec<Value>, primitives: Vec<Value>) -> Value
{
    json!({"width_mm":width,"height_mm":height,"view_box_mm":[0,0,width,height],"viewports":viewports,
        "primitives":primitives,"title_rows":[],"notes":[]})
}

/// @brief 각 쪽의 필수 표제와 사용자가 선택한 안내문을 같은 원문으로 기록하고 그린다.
fn title_pages(pages: &mut [Value], document: &Value, snapshot: &Value, paper: &Paper, options: &Value) -> Result<()>
{
    let name = document["metadata"]["name"].as_str().ok_or(Error::Integrity("도면 표제의 원래 설계 이름이 없습니다."))?;
    let revision = document["revision_id"].as_str().ok_or(Error::Integrity("도면 표제에 고정 개정이 없습니다."))?;
    let digest = snapshot["content_hash"].as_str().ok_or(Error::Integrity("도면 표제의 스냅샷 해시가 없습니다."))?;
    let sheet = options["sheet"].as_str().expect("검증한 종이 종류");
    let scale = display_significant_number(paper.scale,9);
    let total = pages.len();
    for (index,page) in pages.iter_mut().enumerate()
    {
        let title = [format!("TraceWave Studio / {name}"),format!("축척 {scale}:1 / 단위 mm / {sheet} / {}/{total}",index+1),
            format!("개정 {revision}"),format!("스냅샷 {digest}")];
        let mut add = vec![rule([12.0,38.0],[paper.width-12.0,38.0],BLUE,0.18)];
        add.extend(title.iter().enumerate().map(|(index,line)| text(12.0,32.0-index as f64*5.0,line,2.6,"left")));
        page["title_rows"] = json!(title.iter().map(|line| json!({"label":"원본","value":line})).collect::<Vec<_>>());
        if options["notes"] == true
        {
            let notices = [
                "제작/측정 조건: 원문 확인, 미기록 값은 미정 / CAD 수치 공차 1e-06 mm",
                "출력 형식 검사는 RF 성능 또는 제작 적합성 검증이 아닙니다.",
            ];
            page["notes"] = json!(notices);
            for (line, notice) in notices.into_iter().enumerate()
            {
                add.push(text(12.0, 12.0 - line as f64 * 5.0, notice, 2.5, "left"));
            }
        }
        page["primitives"].as_array_mut().expect("도면 쪽의 벡터 목록").extend(add);
    }
    Ok(())
}

fn rule(start: Point, end: Point, stroke: [u8;3], width: f64) -> Value
{
    json!({"kind":"line","start":start,"end":end,"stroke":stroke,"stroke_width_mm":width,"fill":null,"role":"annotation"})
}

fn text(x: f64, y: f64, value: &str, height: f64, align: &str) -> Value
{
    json!({"kind":"text","position":[x,y],"text":value,"height_mm":height,"align":align,"rotation_deg":0,
        "fill":INK,"stroke":null,"stroke_width_mm":0,"role":"annotation"})
}

fn wrap(text: &str, width: f64, height: f64) -> Vec<String>
{
    fn measure(text: &str, height: f64) -> f64
    {
        text.chars().map(|value| height*if u32::from(value)>255 {1.05} else {0.62}).sum()
    }
    let mut lines = Vec::new();
    for paragraph in text.split('\n')
    {
        let mut words = Vec::new();
        let mut start = None;
        for (index,ch) in paragraph.char_indices()
        {
            if ch.is_whitespace()
            {
                if let Some(first) = start.take()
                {
                    words.push((first,index));
                }
            }
            else if start.is_none()
            {
                start = Some(index);
            }
        }
        if let Some(first) = start
        {
            words.push((first,paragraph.len()));
        }
        let mut current = String::new();
        let mut cursor = 0;
        let mut previous_end = 0;
        while cursor < words.len()
        {
            let (start,mut end) = words[cursor];
            let word = &paragraph[start..end];
            cursor += 1;
            if let Some(&(unit_start,unit_end)) = words.get(cursor)
                && ["mm","mm^2","mm^3","deg","rad","m","um","mil","in"].contains(&paragraph[unit_start..unit_end].trim_end_matches([',',';',':',')',']']))
                && word.chars().last().is_some_and(|digit| digit.is_ascii_digit())
            {
                end = unit_end;
                cursor += 1;
            }
            let token = &paragraph[start..end];
            let separator = &paragraph[previous_end..start];
            previous_end = end;
            if measure(token,height) > width
            {
                if !current.is_empty()
                {
                    lines.push(std::mem::take(&mut current));
                }
                for character in token.chars()
                {
                    let extra = height*if u32::from(character)>255 {1.05} else {0.62};
                    if measure(&current,height)+extra > width
                    {
                        lines.push(std::mem::take(&mut current));
                    }
                    current.push(character);
                }
            }
            else
            {
                if !current.is_empty() && measure(&current,height)+measure(separator,height)+measure(token,height) > width
                {
                    lines.push(std::mem::take(&mut current));
                }
                else
                {
                    current.push_str(separator);
                }
                current.push_str(token);
            }
        }
        lines.push(current);
    }
    lines
}

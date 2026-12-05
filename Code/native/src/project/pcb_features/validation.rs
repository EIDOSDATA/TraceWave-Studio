//! @brief PCB 편집의 원래 수량과 설계 참조, 유한 형상 범위를 검증한다.

use super::*;
use crate::project::{design_edit, network_import};

const COMMON: &[&str] = &["id", "name", "source_refs", "origin"];
const FLAGS: &[&str] = &["tracks", "vias", "pads", "copper_pours", "footprints"];

fn fields(value: &Value, required: &[&str], field: &'static str) -> Result<()>
{
    if !exact(value, required)
    {
        return Err(Error::Schema("PCB 원본에 필요한 JSON 필드가 다릅니다.").at_field(field));
    }
    Ok(())
}

/// @brief 문서에 저장한 수량과 참조는 그대로 두고 새 값·단위 입력만 정규화한다.
pub(super) fn scalar(document: &Value, value: &mut Value, dimension: &str, field: &'static str, positive: bool) -> Result<Option<f64>>
{
    let quantity = if exact(value, &["parameter_id"])
    {
        identifier(&value["parameter_id"])?;
        let id = value["parameter_id"].as_str().unwrap_or_default();
        &document["parameters"].get(id).ok_or_else(|| Error::Reference("선택한 매개변수 원본이 없습니다.").at_field(field))?["quantity"]
    }
    else
    {
        *value = network_import::sweep_quantity_value(value,dimension).map_err(|error| error.at_field(field))?;
        value
    };
    if quantity["dimension"] != dimension
    {
        return Err(Error::Unit("수량의 차원과 실제 필드가 다릅니다.").at_field(field));
    }
    let number = quantity["value_si"].as_f64();
    if positive && number.is_some_and(|number| number <= 0.0)
    {
        return Err(Error::Schema("수량이 허용된 양수 또는 비음수 범위를 벗어났습니다.").at_field(field));
    }
    Ok(number)
}

fn point(document: &Value, value: &mut Value, field: &'static str, positive: bool) -> Result<[Option<f64>; 2]>
{
    let array = value.as_array_mut().filter(|array| array.len() == 2)
        .ok_or_else(|| Error::Schema("좌표 또는 크기 수량 두 개가 필요합니다.").at_field(field))?;
    let x = scalar(document, &mut array[0], "length", field, positive)?;
    let y = scalar(document, &mut array[1], "length", field, positive)?;
    Ok([x,y])
}

pub(super) fn placement(document: &Value, value: &mut Value) -> Result<()>
{
    fields(value, &["origin", "rotation", "side"], "placement")?;
    point(document, &mut value["origin"], "placement.origin", false)?;
    scalar(document, &mut value["rotation"], "angle", "placement.rotation", false)?;
    if !value["side"].is_null() && !matches!(value["side"].as_str(), Some("top" | "bottom"))
        || rows(&value["origin"]).iter().chain([&value["rotation"]]).any(|item| item.get("parameter_id").is_some())
    {
        return Err(Error::Schema("배치에는 리터럴 수량과 상·하면 또는 미정을 사용하십시오.").at_field("placement"));
    }
    Ok(())
}

/// @brief 모양의 허용한 좌표와 치수만 고치고 모든 원래 수량의 상태를 검증한다.
pub(super) fn shape(document: &Value, value: &mut Value, section: &str) -> Result<()>
{
    let kind = value["kind"].as_str().unwrap_or_default();
    let keys: &[&str] = match (section,kind)
    {
        ("hole", "rectangle" | "polygon") | ("cutout", "rectangle") =>
            return Err(Error::Unsupported("지원하지 않는 평면 형상 종류입니다.").at_field("shape.kind")),
        (_, "polygon") => return polygon(document, value, section == "cutout"),
        (_, "circle") => &["kind","center","diameter"],
        (_, "rectangle") => &["kind","center","size","rotation"],
        (_, "capsule") => &["kind","center","finished_length","finished_width","rotation"],
        _ => return Err(Error::Unsupported("지원하지 않는 평면 형상 종류입니다.").at_field("shape.kind")),
    };
    let kind = kind.to_owned();
    fields(value,keys,"shape")?;
    point(document,&mut value["center"],"shape.center",false)?;
    match kind.as_str()
    {
        "circle" =>
        {
            scalar(document,&mut value["diameter"],"length","shape.diameter",true)?;
        }
        "rectangle" =>
        {
            point(document,&mut value["size"],"shape.size",true)?;
            scalar(document,&mut value["rotation"],"angle","shape.rotation",false)?;
        }
        _ =>
        {
            let length = scalar(document,&mut value["finished_length"],"length","shape.finished_length",true)?;
            let width = scalar(document,&mut value["finished_width"],"length","shape.finished_width",true)?;
            scalar(document,&mut value["rotation"],"angle","shape.rotation",false)?;
            if length.zip(width).is_some_and(|(length,width)| length <= width)
            {
                return Err(Error::Geometry("슬롯의 완성 전체 길이는 폭보다 커야 합니다.").at_field("shape"));
            }
        }
    }
    Ok(())
}

fn polygon(document: &Value, value: &mut Value, cutout: bool) -> Result<()>
{
    fields(value,&["kind","outer","holes"],"shape")?;
    let mut holes = value["holes"].take();
    let rings = holes.as_array_mut().filter(|rows| rows.len() <= 8 && (!cutout || rows.is_empty()))
        .ok_or_else(|| Error::Schema("다각형 구멍 수 또는 절삭 내부 섬이 유효하지 않습니다.").at_field("shape.holes"))?;
    let mut points = 0;
    for ring in std::iter::once(&mut value["outer"]).chain(rings)
    {
        let vertices = ring.as_array_mut().filter(|ring| ring.len() >= 3)
            .ok_or_else(|| Error::Resource("각 다각형 경계에 세 점 이상이 필요합니다.").at_field("shape"))?;
        points += vertices.len();
        if points > 64
        {
            return Err(Error::Resource("다각형의 외곽과 구멍은 합계 64점 이내여야 합니다.").at_field("shape"));
        }
        for vertex in vertices
        {
            point(document,vertex,"shape.point",false)?;
        }
    }
    value["holes"] = holes;
    let projected = crate::project::drawing::pcb_board::profile_shape(document,value)?;
    let project_ring = |ring: &Value| rows(ring).iter().map(|point|
        Some(geo::Coord {x:point[0].as_f64()?, y:point[1].as_f64()?})).collect::<Option<Vec<_>>>().map(geo::LineString::new);
    let outer = project_ring(&projected["outer_mm"]);
    let holes = rows(&projected["holes_mm"]).iter().map(project_ring).collect::<Option<Vec<_>>>();
    if let Some((outer,holes)) = outer.zip(holes)
    {
        design_edit::validate_geometry_region(&geo::Polygon::new(outer,holes),"shape")?;
    }
    Ok(())
}

fn reference<'a>(value: &Value, choices: &'a [Value], optional: bool, field: &'static str) -> Result<Option<&'a Value>>
{
    if optional && value.is_null()
    {
        return Ok(None);
    }
    identifier(value)?;
    object(choices,value).map(Some).ok_or_else(|| Error::Schema("참조한 설계 객체가 없거나 제거되었습니다.").at_field(field))
}

fn references<'a>(value: &Value, choices: &'a [Value], maximum: usize, field: &'static str) -> Result<Vec<&'a Value>>
{
    let ids = value.as_array().filter(|list| list.len() <= maximum)
        .ok_or_else(|| Error::Resource("PCB 참조 목록의 상한을 초과했습니다.").at_field(field))?;
    let mut used = BTreeSet::new();
    let mut selected = Vec::with_capacity(ids.len());
    for id in ids
    {
        let reference = reference(id,choices,false,field)?.expect("필수 참조를 검증했습니다.");
        if !used.insert(identifier(id)?)
        {
            return Err(Error::Conflict("같은 PCB 참조가 중복되었습니다.").at_field(field));
        }
        selected.push(reference);
    }
    Ok(selected)
}

fn text(value: &Value, maximum: usize, field: &'static str) -> Result<()>
{
    if value.as_str().is_none_or(|name| name.trim().is_empty() || name.chars().count() > maximum || name.contains('\0'))
    {
        return Err(Error::Schema("비어 있거나 범위를 벗어난 PCB 문자열입니다.").at_field(field));
    }
    Ok(())
}

struct Context<'a>
{
    document: &'a Value,
    frames: Vec<Value>,
    layers: Vec<Value>,
    pads: Vec<Value>,
    holes: Vec<Value>,
    surfaces: &'a [Value],
}

impl<'a> Context<'a>
{
    fn new(document: &'a Value) -> Self
    {
        let geometry = rows(&document["geometry"]);
        let filter_geometry = |kind: &str| geometry.iter().filter(|item| item["kind"] == kind).cloned().collect::<Vec<_>>();
        let mut holes = filter_geometry("via");
        holes.extend_from_slice(rows(&document["pcb"]["holes"]));
        Self {document, frames: document["frames"].as_object().into_iter().flat_map(|map| map.values().cloned()).collect(),
            layers: rows(&document["stackup"]).iter().filter(|item| item["role"] == "conductor").cloned().collect(),
            pads: filter_geometry("pad"), holes, surfaces: rows(&document["extensions"]["rfad.physical_setup"]["surfaces"])}
    }
}

pub(super) fn normalize_record(document: &Value, section: Section, row: &Value) -> Result<Value>
{
    let mut row = row.clone();
    validate_record(&Context::new(document),section,&mut row)?;
    Ok(row)
}

fn validate_record(context: &Context<'_>, section: Section, row: &mut Value) -> Result<()>
{
    let document = context.document;
    let required: &[&str] = match section.name
    {
        "cutout" => &["frame_id","shape","surface_cut_ids"],
        "hole" => &["frame_id","shape","span","plating","tool_diameter","surface_cut_ids"],
        "artwork_layer" => &["role","side","use_state","physical_surface_id"],
        "aperture" => &["artwork_layer_id","definition"],
        "keepout" if row.get("all_conductor_layers").is_some() => &["frame_id","shape","layer_ids","prohibit","all_conductor_layers"],
        "keepout" => &["frame_id","shape","layer_ids","prohibit"],
        "footprint" => &["reference","value","library_id","placement","members","pins","edit_state","placement_envelope"],
        _ => unreachable!(),
    };
    let keys = COMMON.iter().chain(required).copied().collect::<Vec<_>>();
    fields(row,&keys,"record")?;
    identifier(&row["id"])?;
    text(&row["name"],256,"record.name")?;
    if row["name"].as_str().is_some_and(|name| name.trim() != name || name.chars().any(char::is_control))
    {
        return Err(Error::Schema("PCB 이름의 앞뒤 공백과 제어 문자를 제거하십시오.").at_field("record.name"));
    }
    let sources = row["source_refs"].as_array().filter(|items| items.len() <= 128)
        .ok_or_else(|| Error::Schema("PCB 출처는 최대 128개 문자열 목록이어야 합니다.").at_field("record.source_refs"))?;
    for source in sources
    {
        text(source,1024,"record.source_refs")?;
    }
    if !row["origin"].is_null()
    {
        let origin = &row["origin"];
        fields(origin,&["import_id","source_object_id"],"record.origin")?;
        let imported = reference(&origin["import_id"],rows(&document["pcb"]["imports"]),false,"record.origin")?
            .expect("필수 수입 원본을 확인했습니다.");
        text(&origin["source_object_id"],1024,"record.origin.source_object_id")?;
        if !rows(&imported["bindings"]).iter().any(|binding| binding["collection"] == section.path
            && binding["id"] == row["id"] && binding["source_object_id"] == origin["source_object_id"])
        {
            return Err(Error::Conflict("객체의 수입 출처와 보존한 원본 대응이 다릅니다.").at_field("record.origin"));
        }
    }
    if matches!(section.name,"cutout" | "hole" | "keepout")
    {
        reference(&row["frame_id"],&context.frames,false,"record.frame_id")?;
        shape(document,&mut row["shape"],section.name)?;
    }
    match section.name
    {
        "cutout" =>
        {
            references(&row["surface_cut_ids"],context.surfaces,64,"record.surface_cut_ids")?;
        }
        "hole" =>
        {
            validate_hole(context,row)?;
        }
        "artwork_layer" =>
        {
            if !matches!(row["role"].as_str(),Some("solder_mask" | "solder_paste"))
                || !matches!(row["side"].as_str(),Some("top" | "bottom"))
                || !matches!(row["use_state"].as_str(),Some("used" | "not_used" | "unknown"))
            {
                return Err(Error::Schema("제조 이미지의 역할, 면 또는 사용 상태가 유효하지 않습니다.").at_field("record"));
            }
            reference(&row["physical_surface_id"],context.surfaces,true,"record.physical_surface_id")?;
        }
        "aperture" =>
        {
            validate_aperture(context,row)?;
        }
        "keepout" =>
        {
            validate_keepout(context,row)?;
        }
        "footprint" =>
        {
            validate_footprint(context,row)?;
        }
        _ => unreachable!(),
    }
    Ok(())
}

fn validate_hole(context: &Context<'_>, row: &mut Value) -> Result<()>
{
    fields(&row["span"],&["kind"],"record.span")?;
    if row["span"]["kind"] != "through_base_stackup"
    {
        return Err(Error::Unsupported("현재 기계 홀은 기본 적층 관통만 지원합니다.").at_field("record.span"));
    }
    let plating = &mut row["plating"];
    fields(plating,&["state","thickness","material_ref","net_id","pad_ids"],"record.plating")?;
    if !matches!(plating["state"].as_str(),Some("plated" | "unplated" | "unknown"))
    {
        return Err(Error::Schema("도금 상태가 유효하지 않습니다.").at_field("record.plating.state"));
    }
    let document = context.document;
    let thickness = scalar(document,&mut plating["thickness"],"length","plating.thickness",true)?;
    reference(&plating["material_ref"],rows(&document["materials"]),true,"plating.material_ref")?;
    reference(&plating["net_id"],rows(&document["nets"]),true,"plating.net_id")?;
    let pads = references(&plating["pad_ids"],&context.pads,8,"plating.pad_ids")?;
    if plating["state"] != "plated" && (thickness.is_some() || !plating["material_ref"].is_null() || !plating["net_id"].is_null() || !pads.is_empty())
    {
        return Err(Error::Schema("도금이 확정된 홀에만 도금 수량과 전기 접속을 지정하십시오.").at_field("record.plating"));
    }
    if pads.iter().any(|pad| pad["net_id"] != plating["net_id"])
    {
        return Err(Error::Conflict("도금 홀과 연결 패드의 net이 다릅니다.").at_field("plating.pad_ids"));
    }
    scalar(document,&mut row["tool_diameter"],"length","tool_diameter",true)?;
    references(&row["surface_cut_ids"],context.surfaces,64,"record.surface_cut_ids")?;
    Ok(())
}

fn validate_aperture(context: &Context<'_>, row: &mut Value) -> Result<()>
{
    let document = context.document;
    let artwork = reference(&row["artwork_layer_id"],rows(&document["pcb"]["artwork_layers"]),false,"record.artwork_layer_id")?
        .expect("필수 제조 층을 검증했습니다.");
    if artwork["use_state"] != "used"
    {
        return Err(Error::Schema("활성 개구에는 명시적으로 사용하는 제조 이미지 층이 필요합니다.").at_field("record.artwork_layer_id"));
    }
    let definition = &mut row["definition"];
    match definition["mode"].as_str()
    {
        Some("explicit_shape") =>
        {
            fields(definition,&["mode","shape"],"record.definition")?;
            shape(document,&mut definition["shape"],"aperture")?;
        }
        Some("pad_margin") =>
        {
            fields(definition,&["mode","pad_id","margin","size_ratio"],"record.definition")?;
            reference(&definition["pad_id"],&context.pads,false,"record.definition.pad_id")?;
            scalar(document,&mut definition["margin"],"length","definition.margin",false)?;
            scalar(document,&mut definition["size_ratio"],"dimensionless","definition.size_ratio",false)?;
        }
        _ => return Err(Error::Schema("개구의 명시 형상 또는 패드 여유 모드를 선택하십시오.").at_field("record.definition")),
    }
    crate::project::drawing::pcb_board::aperture_preview(document,row)?;
    Ok(())
}

fn validate_keepout(context: &Context<'_>, row: &Value) -> Result<()>
{
    let layers = references(&row["layer_ids"],&context.layers,64,"record.layer_ids")?;
    let all = row.get("all_conductor_layers").map_or(Some(false),Value::as_bool)
        .ok_or_else(|| Error::Schema("모든 도체층의 적용 여부를 명시하십시오.").at_field("record.all_conductor_layers"))?;
    let flags = &row["prohibit"];
    fields(flags,FLAGS,"record.prohibit")?;
    if FLAGS.iter().any(|key| !flags[*key].is_boolean()) || !FLAGS.iter().any(|key| flags[*key] == true)
    {
        return Err(Error::Schema("금지할 객체 종류를 하나 이상 명시하십시오.").at_field("record.prohibit"));
    }
    if !all && layers.is_empty() && FLAGS[..4].iter().any(|key| flags[*key] == true)
    {
        return Err(Error::Schema("도체 금지 규칙에는 명시한 도체층이 필요합니다.").at_field("record.layer_ids"));
    }
    Ok(())
}

pub(super) fn members<'a>(document: &'a Value, collection: &str) -> Result<&'a [Value]>
{
    match collection
    {
        "geometry" => Ok(rows(&document["geometry"])),
        "holes" | "apertures" | "keepouts" => Ok(rows(&document["pcb"][collection])),
        _ => Err(Error::Unsupported("지원하지 않는 풋프린트 멤버 종류입니다.").at_field("record.members")),
    }
}

fn validate_footprint(context: &Context<'_>, row: &mut Value) -> Result<()>
{
    for key in ["reference","value","library_id"]
    {
        if !row[key].is_null()
        {
            text(&row[key],256,"record")?;
        }
    }
    if !matches!(row["edit_state"].as_str(),Some("original" | "locally_modified" | "custom"))
        || row["origin"].is_null() && row["edit_state"] != "custom"
    {
        return Err(Error::Schema("풋프린트 출처와 수정 상태가 다릅니다.").at_field("record.edit_state"));
    }
    let document = context.document;
    placement(document,&mut row["placement"])?;
    if !row["placement_envelope"].is_null()
    {
        shape(document,&mut row["placement_envelope"],"footprint")?;
    }
    let owned = row["members"].as_array().filter(|list| list.len() <= 64)
        .ok_or_else(|| Error::Resource("풋프린트 멤버는 최대 64개입니다.").at_field("record.members"))?;
    let pins = row["pins"].as_array().filter(|list| list.len() <= 64)
        .ok_or_else(|| Error::Resource("풋프린트 핀은 최대 64개입니다.").at_field("record.pins"))?;
    let mut identities = BTreeSet::new();
    for member in owned
    {
        fields(member,&["collection","id"],"record.members")?;
        let collection = members(document,member["collection"].as_str().unwrap_or_default())?;
        reference(&member["id"],collection,false,"record.members.id")?;
        if !identities.insert(identifier(&member["id"])?)
        {
            return Err(Error::Conflict("한 풋프린트에 같은 멤버가 두 번 들어 있습니다.").at_field("record.members"));
        }
    }
    let mut used_numbers = BTreeSet::new();
    for pin in pins
    {
        fields(pin,&["number","pad_ids","hole_id"],"record.pins")?;
        text(&pin["number"],128,"record.pins.number")?;
        if !used_numbers.insert(pin["number"].as_str().unwrap_or_default())
        {
            return Err(Error::Conflict("같은 풋프린트의 핀 번호가 중복됩니다.").at_field("record.pins.number"));
        }
        let pads = references(&pin["pad_ids"],&context.pads,8,"record.pins.pad_ids")?;
        let Some(first) = pads.first()
        else
        {
            return Err(Error::Schema("핀은 소유한 실제 패드에 연결되어야 합니다.").at_field("record.pins.pad_ids"));
        };
        check_pin_net(&identities,&pads,first,reference(&pin["hole_id"],&context.holes,true,"record.pins.hole_id")?)?;
    }
    Ok(())
}

fn check_pin_net(owned: &BTreeSet<Uuid>, pads: &[&Value], first: &Value, hole: Option<&Value>) -> Result<()>
{
    for pad in pads
    {
        if !owned.contains(&identifier(&pad["id"])?)
        {
            return Err(Error::Schema("핀은 풋프린트가 소유한 패드에 연결되어야 합니다.").at_field("record.pins.pad_ids"));
        }
        if pad["net_id"] != first["net_id"]
        {
            return Err(Error::Conflict("같은 핀의 패드 net이 다릅니다.").at_field("record.pins.pad_ids"));
        }
    }
    if let Some(hole) = hole
    {
        if !owned.contains(&identifier(&hole["id"])?)
        {
            return Err(Error::Schema("핀의 홀도 같은 풋프린트가 소유해야 합니다.").at_field("record.pins.hole_id"));
        }
        if hole.get("plating").unwrap_or(hole)["net_id"] != first["net_id"]
        {
            return Err(Error::Conflict("핀의 홀과 패드 net이 다릅니다.").at_field("record.pins.hole_id"));
        }
    }
    Ok(())
}

/// @brief 후보 전체에서 직접 편집이 바꾼 소유 관계, 안정 ID, 참조를 다시 대조한다.
pub(in crate::project) fn document(candidate: &Value) -> Result<()>
{
    let context = Context::new(candidate);
    let mut ids = BTreeSet::new();
    let mut add_id = |id: &Value| { identifier(id).map(|id| ids.insert(id)) };
    for id in [&candidate["project_id"], &candidate["revision_id"], &candidate["board"]["id"]].into_iter()
        .chain(rows(&candidate["parent_revision_ids"]))
    {
        add_id(id)?;
    }
    for row in candidate["frames"].as_object().into_iter().chain(candidate["parameters"].as_object()).flat_map(|map| map.values())
    {
        add_id(&row["id"])?;
    }
    for collection in candidate.as_object().into_iter().flat_map(|map| map.values()).filter_map(Value::as_array)
    {
        for row in collection
        {
            if let Some(id) = row.get("id")
            {
                add_id(id)?;
            }
        }
    }
    let physical = &candidate["extensions"]["rfad.physical_setup"];
    for row in rows(&physical["surfaces"]).iter().chain(rows(&physical["parts"])).chain(rows(&physical["scenarios"]))
    {
        add_id(&row["id"])?;
    }
    for row in rows(&candidate["targets"])
    {
        add_id(&row["revision_id"])?;
    }
    let imports = rows(&candidate["pcb"]["imports"]);
    let mut count = imports.len() + ["materials","stackup","nets","geometry","ports"].iter()
        .map(|key| rows(&candidate[*key]).len()).sum::<usize>();
    for row in imports
    {
        add_id(&row["id"])?;
    }
    for section in SECTIONS
    {
        let items = section.records(candidate);
        count += items.len();
        if items.len() > section.limit
        {
            return Err(Error::Resource("PCB 원본 레코드 상한을 초과했습니다.").at_field(section.path));
        }
        let mut names = BTreeSet::new();
        let mut previous = None;
        for row in items
        {
            let id = identifier(&row["id"])?;
            if !add_id(&row["id"])? || !names.insert(row["name"].as_str().unwrap_or_default())
            {
                return Err(Error::Conflict("PCB 원본의 이름 또는 안정 ID가 중복되었습니다.").at_field(section.path));
            }
            if previous.is_some_and(|previous| previous >= id)
            {
                return Err(Error::Schema("PCB 원본은 UUID 순서로 저장하십시오.").at_field(section.path));
            }
            previous = Some(id);
            validate_record(&context,section,&mut row.clone())?;
        }
    }
    if count > 256
    {
        return Err(Error::Resource("PCB를 포함한 설계 객체는 최대 256개입니다.").at_field("pcb"));
    }
    let mut roles = BTreeSet::new();
    if rows(&candidate["pcb"]["artwork_layers"]).iter().any(|row|
        !roles.insert((row["role"].as_str(),row["side"].as_str())))
    {
        return Err(Error::Conflict("같은 역할과 면의 제조 이미지 층이 중복되었습니다.").at_field("pcb.artwork_layers"));
    }
    let sources = rows(&candidate["pcb"]["footprints"]).iter().map(|owner| rows(&owner["members"]).len()).sum::<usize>();
    let owners = owner_map(candidate);
    if owners.len() != sources
    {
        return Err(Error::Conflict("객체는 최대 한 풋프린트에 한 번만 속할 수 있습니다.").at_field("pcb.footprints.members"));
    }
    for row in rows(&candidate["pcb"]["apertures"]).iter().filter(|row| row["definition"]["mode"] == "pad_margin")
    {
        let id = row["id"].as_str().unwrap_or_default();
        let pad = row["definition"]["pad_id"].as_str().unwrap_or_default();
        if let Some(owner) = owners.get(&("apertures",id))
            && Some(owner) != owners.get(&("geometry",pad))
        {
            return Err(Error::Conflict("소유 개구는 같은 풋프린트 패드만 참조할 수 있습니다.").at_field("pcb.apertures.definition.pad_id"));
        }
    }
    super::super::constraints::validate(candidate)?;
    Ok(())
}

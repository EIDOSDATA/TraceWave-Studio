//! @brief 풋프린트의 실제 월드 좌표를 새 배치에 원자적으로 옮긴다.

use super::*;
use crate::project::{canvas_scene, pcb_import::PcbPlacementMotion};

pub(super) fn apply(document: &mut Value, values: &Value) -> Result<()>
{
    let id = &values["id"];
    identifier(id)?;
    let mut owner = object(rows(&document["pcb"]["footprints"]),id).cloned()
        .ok_or_else(|| Error::Conflict("배치할 풋프린트가 없습니다.").at_field("id"))?;
    let old = &owner["placement"];
    let mut placement = values["placement"].clone();
    validation::placement(document,&mut placement)?;
    if old["side"].is_null() || placement["side"].is_null()
    {
        return Err(Error::Conflict("풋프린트에 이전과 새 배치 면을 지정하십시오.").at_field("placement.side"));
    }
    let flip = old["side"] != placement["side"];
    let angle = |value: &Value| canvas_scene::quantity(document,value,"angle","deg");
    let motion = PcbPlacementMotion::new(
        canvas_scene::point(document,&old["origin"])?,
        canvas_scene::point(document,&placement["origin"])?,
        angle(&old["rotation"])?,angle(&placement["rotation"])?,flip);
    let members = rows(&owner["members"]).to_vec();
    if rows(&document["ports"]).iter().any(|port| members.iter().any(|member|
        ["positive_geometry_id","reference_geometry_id"].iter().any(|key| port[*key] == member["id"])))
    {
        return Err(Error::Unsupported("급전 참조를 함께 검토하는 풋프린트 배치가 필요합니다.").at_field("ports"));
    }
    let mut conductors = rows(&document["stackup"]).iter().filter(|layer| layer["role"] == "conductor").collect::<Vec<_>>();
    conductors.sort_by_key(|layer| layer["order"].as_u64());
    if flip && conductors.len() < 2
    {
        return Err(Error::Unsupported("상하면 반전에는 양면의 실제 도체층이 필요합니다.").at_field("stackup"));
    }
    let layer_map = conductors.iter().zip(conductors.iter().rev()).map(|(left,right)|
        (left["id"].as_str().unwrap_or_default().to_owned(),right["id"].clone())).collect::<BTreeMap<_,_>>();
    for member in members
    {
        let collection = member["collection"].as_str().unwrap_or_default();
        let parent = member_parent(document,collection)?;
        let mut row = object(validation::members(document,collection)?,&member["id"]).cloned()
            .ok_or_else(|| Error::Reference("풋프린트의 원래 멤버가 없습니다.").at_field("record.members"))?;
        match collection
        {
            "geometry" => edit_geometry(document,&motion,flip,&layer_map,&mut row)?,
            "apertures" => edit_aperture(document,&motion,flip,&mut row)?,
            _ =>
            {
                transform_shape(document,&motion,&mut row["shape"])?;
                if flip && let Some(layers) = row["layer_ids"].as_array_mut()
                {
                    for layer in layers
                    {
                        *layer = mirrored_layer(&layer_map,layer)?;
                    }
                }
            }
        }
        replace(document,parent,collection,row)?;
    }
    if !owner["placement_envelope"].is_null()
    {
        transform_shape(document,&motion,&mut owner["placement_envelope"])?;
    }
    owner["placement"] = placement;
    replace(document,"pcb","footprints",owner)
}

fn edit_geometry(document: &Value, motion: &PcbPlacementMotion, flip: bool, layers: &BTreeMap<String,Value>, row: &mut Value) -> Result<()>
{
    match row["kind"].as_str()
    {
        Some("planar_region") => transform_polygon(document,motion,row)?,
        Some("line_path") =>
        {
            transform_point(document,motion,&mut row["start"])?;
            transform_point(document,motion,&mut row["end"])?;
        }
        _ => transform_point(document,motion,&mut row["center"])?,
    }
    for key in ["rotation","start_angle"]
    {
        if let Some(angle) = row.get_mut(key)
        {
            transform_angle(document,angle,|angle| motion.transform_angle(angle))?;
        }
    }
    if flip
    {
        if let Some(sweep) = row.get_mut("sweep_angle")
        {
            transform_angle(document,sweep,|angle| -angle)?;
        }
        let start = mirrored_layer(layers,&row["layer_id"])?;
        if let Some(end) = row.get("end_layer_id")
        {
            row["layer_id"] = mirrored_layer(layers,end)?;
            row["end_layer_id"] = start;
        }
        else
        {
            row["layer_id"] = start;
        }
    }
    super::super::super::design_edit::validate_pcb_member_geometry(document,row,"footprint.member")
}

fn mirrored_layer(layers: &BTreeMap<String,Value>, id: &Value) -> Result<Value>
{
    layers.get(id.as_str().unwrap_or_default()).cloned()
        .ok_or_else(|| Error::Reference("풋프린트의 원래 도체층을 대응할 수 없습니다.").at_field("layer_id"))
}

fn edit_aperture(document: &Value, motion: &PcbPlacementMotion, flip: bool, row: &mut Value) -> Result<()>
{
    if row["definition"]["mode"] == "explicit_shape"
    {
        transform_shape(document,motion,&mut row["definition"]["shape"])?;
    }
    if flip
    {
        let artwork = rows(&document["pcb"]["artwork_layers"]);
        let source = object(artwork,&row["artwork_layer_id"])
            .ok_or_else(|| Error::Reference("원래 제조 이미지 층을 찾을 수 없습니다.").at_field("artwork_layer_id"))?;
        let target = artwork.iter().find(|layer|
            layer["role"] == source["role"] && layer["side"] != source["side"] && layer["use_state"] == "used")
            .ok_or_else(|| Error::Conflict("반대면의 실제 사용하는 제조 이미지 층이 필요합니다.").at_field("artwork_layer_id"))?;
        row["artwork_layer_id"] = target["id"].clone();
    }
    Ok(())
}

fn transform_shape(document: &Value, motion: &PcbPlacementMotion, shape: &mut Value) -> Result<()>
{
    if shape["kind"] == "polygon"
    {
        return transform_polygon(document,motion,shape);
    }
    transform_point(document,motion,&mut shape["center"])?;
    if let Some(rotation) = shape.get_mut("rotation")
    {
        transform_angle(document,rotation,|angle| motion.transform_angle(angle))?;
    }
    Ok(())
}

fn transform_polygon(document: &Value, motion: &PcbPlacementMotion, value: &mut Value) -> Result<()>
{
    let mut holes = value["holes"].take();
    let inside = holes.as_array_mut().ok_or(Error::Schema("풋프린트 다각형의 내부 경계가 필요합니다."))?;
    for ring in std::iter::once(&mut value["outer"]).chain(inside)
    {
        let points = ring.as_array_mut().ok_or(Error::Schema("풋프린트 다각형의 좌표가 필요합니다."))?;
        for point in points
        {
            transform_point(document,motion,point)?;
        }
    }
    value["holes"] = holes;
    Ok(())
}

fn transform_point(document: &Value, motion: &PcbPlacementMotion, point: &mut Value) -> Result<()>
{
    let original = canvas_scene::point(document,point)?;
    let destination = motion.transform_point(original)?;
    for (index,value) in destination.into_iter().enumerate()
    {
        if value != original[index]
        {
            update(&mut point[index],value * 1e-3,"footprint.member.position")?;
        }
    }
    Ok(())
}

fn transform_angle(document: &Value, angle: &mut Value, transform: impl FnOnce(f64) -> f64) -> Result<()>
{
    let original = canvas_scene::quantity(document,angle,"angle","deg")?;
    let new = transform(original);
    if new != original
    {
        update(angle,new.to_radians(),"footprint.member.angle")?;
    }
    Ok(())
}

fn update(value: &mut Value, si: f64, field: &'static str) -> Result<()>
{
    if value.get("parameter_id").is_some()
    {
        return Err(Error::Conflict("연결한 치수를 직접 움직이려면 원래 매개변수를 수정하십시오.").at_field(field));
    }
    if !si.is_finite()
    {
        return Err(Error::Numeric("재배치 값은 유한해야 합니다.").at_field(field));
    }
    if value["value_si"].as_f64() != Some(si)
    {
        value["value_si"] = json!(si);
        value["status"] = json!("user_entered");
    }
    Ok(())
}

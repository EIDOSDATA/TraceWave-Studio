//! @brief 원래 도체·가공·제조 레코드의 지오메트리를 공개 가져오기 미리보기에 붙인다.

use super::*;
use crate::project::drawing::pcb_board::{aperture_preview,profile_shape};

const FEATURE_LISTS: &[(&str,&str,&str)] = &[
    ("cutout","board","cutouts"),("hole","pcb","holes"),("keepout","pcb","keepouts"),
    ("aperture","pcb","apertures"),("footprint","pcb","footprints"),
];

/// @brief 과거 PCB 목록이 없었던 개정은 기존 2D 응답 형태로 유지한다.
pub(in crate::project) fn show(document: &Value) -> Result<Value>
{
    let mut scene = canvas_scene::candidate_canvas_scene(document)?;
    attach_features(document, &mut scene);
    Ok(scene)
}

/// @brief 선택 목록에 공통 PCB 원문과 객체 소유 정보를 붙인다.
pub(in crate::project) fn attach_features(document: &Value, scene: &mut Value)
{
    if document.get("pcb").is_none() && document["board"].get("cutouts").is_none()
    {
        return;
    }
    let mut owners = BTreeMap::new();
    for footprint in rows(&document["pcb"]["footprints"])
    {
        let id = &footprint["id"];
        for member in rows(&footprint["members"])
        {
            if let (Some(collection),Some(member_id)) = (member["collection"].as_str(),member["id"].as_str())
            {
                owners.insert((collection,member_id),id);
            }
        }
    }
    if let Some(shapes) = scene["shapes"].as_array_mut()
    {
        for shape in shapes
        {
            let id = shape["id"].as_str().unwrap_or_default();
            shape["owner_footprint_id"] = owners.get(&("geometry",id)).map_or(Value::Null,|owner| (*owner).clone());
        }
    }
    let mut features = Vec::new();
    for &(kind,section,collection) in FEATURE_LISTS
    {
        for row in rows(&document[section][collection])
        {
            let shape = match kind
            {
                "aperture" => aperture_preview(document,row),
                "footprint" if row["placement_envelope"].is_null() => Ok(Value::Null),
                "footprint" => profile_shape(document,&row["placement_envelope"]),
                _ => profile_shape(document,&row["shape"]),
            };
            let (value,diagnostic) = match shape
            {
                Ok(value) => (value,Value::Null),
                Err(error) =>
                {
                    let text = error.to_string();
                    let (code,message) = text.split_once(' ').unwrap_or(("E_SCHEMA",text.as_str()));
                    (Value::Null,json!({"code":code,"message_ko":message}))
                }
            };
            let id = row["id"].as_str().unwrap_or_default();
            let owner = owners.get(&(collection,id));
            features.push(json!({"id":row["id"],"kind":kind,"owner_footprint_id":owner,"source_label":row["name"],
                "missing":missing(&value),"shape_mm":value,"diagnostic":diagnostic}));
        }
    }
    scene["pcb_features"] = json!(features);
}

/// @brief 확인되지 않은 개구는 미정으로 유지하고 명시된 음수·무한 치수는 적용을 차단한다.
pub(super) fn verify_apertures(document: &Value) -> Result<()>
{
    for row in rows(&document["pcb"]["apertures"])
    {
        aperture_preview(document,row)?;
    }
    Ok(())
}

fn rows(value: &Value) -> impl Iterator<Item=&Value>
{
    value.as_array().into_iter().flatten()
}

fn missing(value: &Value) -> bool
{
    match value
    {
        Value::Null => true,
        Value::Array(values) => values.iter().any(missing),
        Value::Object(fields) => fields.values().any(missing),
        _ => false,
    }
}

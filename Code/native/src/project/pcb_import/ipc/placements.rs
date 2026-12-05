//! @brief 원문 실장 좌표, 면, 참조 번호와 직접 연결한 패드를 읽는다.

use super::contacts::Contacts;
use super::*;
use crate::project::pcb_import::manufacturing::{angle_remainder,point};

/// @brief 실제 PinRef로 지정된 패드만 부품 후보의 원래 단자로 돌려준다.
pub(super) fn read(root: Node<'_,'_>, step: Node<'_,'_>, layers: &[Node<'_,'_>], scale: f64, contacts: &Contacts)
    -> Vec<Value>
{
    let sides: BTreeMap<_,_> = layers.iter().filter(|layer| layer.attribute("layerFunction") == Some("CONDUCTOR"))
        .filter_map(|layer| Some((layer.attribute("name")?,face(layer.attribute("side")?)?))).collect();
    let kicad = descendants(root,"SoftwarePackage").any(|node| node.attribute("name") == Some("KiCad"));
    let mut values = BTreeMap::new();
    for item in descendants(root,"BomItem")
    {
        let mut declared = descendants(item,"Textual").filter(|property| property.attribute("definitionSource") == Some("KICAD")
            && property.attribute("textualCharacteristicName") == Some("Value"));
        if let Some(value) = declared.next().filter(|_| declared.next().is_none())
        {
            for reference in children(item,"RefDes").filter_map(|node| node.attribute("name"))
            {
                values.insert(reference,value.attribute("textualCharacteristicValue").filter(|value| !value.is_empty()));
            }
        }
    }
    let through: BTreeSet<_> = contacts.holes.iter().flat_map(|hole| values_in(&hole["pads"])).filter_map(Value::as_str).collect();
    let regular: BTreeMap<_,_> = contacts.pads.iter().filter_map(|pad| {
        let id = pad["source_id"].as_str()?;
        (!through.contains(id)).then_some((id,pad))
    }).collect();
    let mut pins = BTreeMap::<_,Vec<Value>>::new();
    for (fi,feature) in children(step,"LayerFeature").enumerate()
    {
        for (si,group) in children(feature,"Set").enumerate()
        {
            for (ci,item) in element_children(group).enumerate()
            {
                let id = format!("contact:{fi}:{si}:{ci}");
                if let Some(pad) = regular.get(id.as_str())
                {
                    let pin = one(item,"PinRef").ok().flatten();
                    if let Some((component,number)) = pin.and_then(|pin| Some((pin.attribute("componentRef")?,pin.attribute("pin")?)))
                        .filter(|(_,number)| !number.is_empty())
                    {
                        let side = pad["layer"].as_str().and_then(|name| sides.get(name).copied());
                        pins.entry(component).or_default().push(json!({"source_id":id,"number":number,"side":side}));
                    }
                }
            }
        }
    }
    let mut names = BTreeSet::new();
    let mut result = Vec::new();
    for component in children(step,"Component")
    {
        let Some(reference) = component.attribute("refDes").filter(|reference| !reference.is_empty()
            && (!kicad || !synthetic_reference(reference))) else
        {
            continue;
        };
        let Some(side) = component.attribute("layerRef").and_then(|name| sides.get(name).copied()) else
        {
            continue;
        };
        let Some((angle,mirror)) = contacts::placement_transform(component) else
        {
            continue;
        };
        if !matches!((side,mirror),("top","false" | "0") | ("bottom","true" | "1"))
        {
            continue;
        }
        let Some(location) = one(component,"Location").ok().flatten() else
        {
            continue;
        };
        let Some(center) = point(location.attribute("x"),location.attribute("y"),scale) else
        {
            continue;
        };
        if result.len() >= 32 || !names.insert(reference)
        {
            return Vec::new();
        }
        let angle = if side == "top" {angle} else {180.0-angle};
        let contacts: Vec<_> = pins.get(reference).into_iter().flatten().filter(|row| row["side"] == side).collect();
        result.push(json!({"source_id":format!("component:{reference}"),"reference":reference,"side":side,"origin_mm":center,
            "rotation_deg":angle_remainder(angle),"value":values.get(reference).copied().flatten(),"pins":contacts}));
    }
    result
}

fn face(raw: &str) -> Option<&'static str>
{
    match raw
    {
        "TOP" => Some("top"),
        "BOTTOM" => Some("bottom"),
        _ => None,
    }
}

fn synthetic_reference(raw: &str) -> bool
{
    raw.strip_prefix("NOREF_").is_some_and(|id| id.len() == 8 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

fn values_in(value: &Value) -> impl Iterator<Item=&Value>
{
    value.as_array().into_iter().flatten()
}

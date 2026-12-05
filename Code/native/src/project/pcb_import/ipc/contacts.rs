//! @brief IPC의 표준 원형·사각 패드, 전체 관통 홀과 명시 적층을 대응한다.

use super::*;
use crate::project::pcb_import::manufacturing::{angle_remainder,distance,number,point};

#[derive(Default)]
pub(super) struct Contacts
{
    pub pads: Vec<Value>,
    pub holes: Vec<Value>,
    pub stack: Vec<Value>,
}

/// @brief 변환 없는 실제 도체층과 원래 지정한 전체 관통 span만 후보로 제공한다.
pub(super) fn read(root: Node<'_,'_>, step: Node<'_,'_>, layers: &[Node<'_,'_>],
    stackups: &[Node<'_,'_>], scale: f64) -> Contacts
{
    let names: BTreeSet<_> = layers.iter().map(|node| node.attribute("name")).collect();
    if names.len() != layers.len()
    {
        return Contacts::default();
    }
    let positive: BTreeMap<_,_> = layers.iter().filter(|node| node.attribute("polarity") == Some("POSITIVE"))
        .filter_map(|node| node.attribute("name").map(|name| (name,*node))).collect();
    let mut result = Contacts {stack:stack_rows(stackups,&positive,scale),..Contacts::default()};
    let conductors: Vec<_> = result.stack.iter().filter(|row| row["role"] == "conductor")
        .filter_map(|row| row["layer"].as_str()).collect();
    let standard = primitives(root);
    let features: Vec<_> = children(step,"LayerFeature").collect();
    let excluded = negative_features(&features);
    for (fi,feature) in features.into_iter().enumerate()
    {
        let Some(name) = feature.attribute("layerRef").filter(|name| !excluded.contains(name)
            && exact_attributes(feature,&["layerRef"])) else
        {
            continue;
        };
        let Some(layer) = positive.get(name).copied() else
        {
            continue;
        };
        for (si,group) in children(feature,"Set").enumerate()
        {
            if group.attributes().any(|field| field.namespace().is_some() || !matches!(field.name(),"net" | "geometry" | "polarity"))
                || children(group,"Xform").next().is_some()
            {
                continue;
            }
            let net = group.attribute("net").unwrap_or("");
            for (ci,node) in element_children(group).enumerate()
            {
                let source = format!("contact:{fi}:{si}:{ci}");
                if tag(node,"Pad") && role(layer) == Some("conductor")
                {
                    if let Some(pad) = pad(node,&standard,scale,&source,name,net)
                    {
                        result.pads.push(pad);
                    }
                }
                else if tag(node,"Hole") && layer.attribute("layerFunction") == Some("DRILL")
                {
                    if let Some(hole) = hole(node,layer,&conductors,scale,&source,net,group.attribute("geometry"))
                    {
                        result.holes.push(hole);
                    }
                }
                if result.pads.len() > 128 || result.holes.len() > 64
                {
                    return Contacts {stack:result.stack,..Contacts::default()};
                }
            }
        }
    }
    connect_holes(&result.pads,&mut result.holes);
    result
}

fn stack_rows(stackups: &[Node<'_,'_>], layers: &BTreeMap<&str,Node<'_,'_>>, scale: f64) -> Vec<Value>
{
    let [stack] = stackups else
    {
        return Vec::new();
    };
    let Some(group) = one(*stack,"StackupGroup").ok().flatten() else
    {
        return Vec::new();
    };
    if children(group,"StackupGroup").next().is_some()
    {
        return Vec::new();
    }
    let mut ordered = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for row in children(group,"StackupLayer")
    {
        let Some(name) = row.attribute("layerOrGroupRef") else
        {
            return Vec::new();
        };
        let Some(layer) = layers.get(name).copied() else
        {
            return Vec::new();
        };
        let Some(role) = role(layer) else
        {
            if matches!(layer.attribute("layerFunction"),Some("SOLDERMASK" | "SOLDERPASTE" | "SILKSCREEN"))
            {
                continue;
            }
            return Vec::new();
        };
        let sequence = row.attribute("sequence").filter(|raw| (1..=8).contains(&raw.len())
            && raw.bytes().all(|byte| byte.is_ascii_digit())).and_then(|raw| raw.parse::<u32>().ok());
        let thick = number(row.attribute("thickness"),scale).filter(|size| *size > 0.0);
        let (Some(sequence),Some(thick)) = (sequence,thick) else
        {
            return Vec::new();
        };
        if !seen.insert(name) || ordered.insert(sequence,json!({"layer":name,"role":role,"thickness_mm":thick})).is_some()
        {
            return Vec::new();
        }
    }
    ordered.into_values().collect()
}

fn role(node: Node<'_,'_>) -> Option<&'static str>
{
    match node.attribute("layerFunction")
    {
        Some("CONDUCTOR") => Some("conductor"),
        Some("DIELCORE" | "DIELPREG") => Some("dielectric"),
        _ => None,
    }
}

fn primitives<'a,'i>(root: Node<'a,'i>) -> BTreeMap<&'a str,Value>
{
    let mut definitions = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for table in descendants(root,"DictionaryStandard")
    {
        let unit = match table.attribute("units")
        {
            Some("MILLIMETER") => Some(1.0),
            Some("INCH") => Some(25.4),
            Some("MICRON") => Some(0.001),
            _ => None,
        };
        for entry in children(table,"EntryStandard")
        {
            let Some(id) = entry.attribute("id") else
            {
                continue;
            };
            if !seen.insert(id)
            {
                definitions.remove(id);
                continue;
            }
            let Some(shape) = only_child(entry).filter(|shape| element_children(*shape).next().is_none()) else
            {
                continue;
            };
            let Some(unit) = unit else
            {
                continue;
            };
            let result = if tag(shape,"Circle")
            {
                number(shape.attribute("diameter"),unit).filter(|width| *width > 0.0)
                    .map(|width| json!({"diameter_mm":width}))
            }
            else if tag(shape,"RectCenter")
            {
                point(shape.attribute("width"),shape.attribute("height"),unit).filter(|size| size.iter().all(|width| *width > 0.0))
                    .map(|size| json!({"pad_shape":"rectangle","size_mm":size}))
            }
            else
            {
                None
            };
            if let Some(result) = result
            {
                definitions.insert(id,result);
            }
        }
    }
    definitions
}

fn pad(node: Node<'_,'_>, primitives: &BTreeMap<&str,Value>, scale: f64, source: &str, layer: &str, net: &str)
    -> Option<Value>
{
    if element_children(node).any(|child| !["Location","StandardPrimitiveRef","PinRef","Xform"].into_iter().any(|name| tag(child,name)))
    {
        return None;
    }
    let transform = placement_transform(node)?;
    let location = one(node,"Location").ok().flatten()?;
    let reference = one(node,"StandardPrimitiveRef").ok().flatten()?;
    let primitive = primitives.get(reference.attribute("id")?)?;
    let center = point(location.attribute("x"),location.attribute("y"),scale)?;
    let mut result = primitive.clone();
    if result.get("size_mm").is_some()
    {
        if !matches!(transform.1,"false" | "0")
        {
            return None;
        }
        result["rotation_deg"] = json!(angle_remainder(transform.0));
    }
    result["source_id"] = json!(source);
    result["layer"] = json!(layer);
    result["net"] = json!(net);
    result["center_mm"] = json!(center);
    result["group"] = json!(node.attribute("padstackDefRef"));
    Some(result)
}

/// @brief 미지정 회전은 단위 변환 없는 배치이며 추가 좌표 변환은 후보에서 제외한다.
pub(super) fn placement_transform<'a,'i>(node: Node<'a,'i>) -> Option<(f64,&'a str)>
{
    let transform = one(node,"Xform").ok()?;
    if let Some(transform) = transform
    {
        if transform.attributes().any(|field| field.namespace().is_some() || !matches!(field.name(),"rotation" | "mirror"))
        {
            return None;
        }
        let angle = number(Some(transform.attribute("rotation").unwrap_or("0")),1.0)?;
        return Some((angle,transform.attribute("mirror").unwrap_or("false")));
    }
    Some((0.0,"false"))
}

fn hole(node: Node<'_,'_>, layer: Node<'_,'_>, conductors: &[&str], scale: f64,
    source: &str, net: &str, group: Option<&str>) -> Option<Value>
{
    if conductors.len() < 2
    {
        return None;
    }
    let span = one(layer,"Span").ok().flatten()?;
    let from = span.attribute("fromLayer")?;
    let to = span.attribute("toLayer")?;
    let first = *conductors.first()?;
    let last = *conductors.last()?;
    if !((from == first && to == last) || (from == last && to == first))
    {
        return None;
    }
    let plating = match node.attribute("platingStatus")
    {
        Some("PLATED" | "VIA") => "plated",
        Some("NONPLATED") => "unplated",
        _ => return None,
    };
    let center = point(node.attribute("x"),node.attribute("y"),scale)?;
    let diameter = number(node.attribute("diameter"),scale).filter(|width| *width > 0.0)?;
    Some(json!({"source_id":source,"net":net,"center_mm":center,"diameter_mm":diameter,"plating":plating,
        "group":group,"span":[from,to],"pads":[]}))
}

/// @brief 같은 도금 홀의 원래 그룹과 넷, 일치한 중심 위치의 패드만 연결한다.
fn connect_holes(pads: &[Value], holes: &mut [Value])
{
    for hole in holes
    {
        if hole["plating"] != "plated" || hole["group"].is_null()
        {
            continue;
        }
        let center = value_point(&hole["center_mm"]);
        let matches: Vec<_> = pads.iter().filter(|pad| {
            pad["group"] == hole["group"] && pad["net"] == hole["net"] && distance(value_point(&pad["center_mm"]),center) <= 1e-6
        }).map(|pad| pad["source_id"].clone()).collect();
        hole["pads"] = json!(matches);
    }
}

fn value_point(value: &Value) -> Point
{
    [value[0].as_f64().expect("읽은 X 좌표"),value[1].as_f64().expect("읽은 Y 좌표")]
}

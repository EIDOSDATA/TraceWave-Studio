//! @brief IPC-2581 Rev C XML의 제조 요약, 닫힌 직선 외곽과 명시 중심선 후보를 읽는다.

use super::manufacturing::{Trace,trace};
use super::*;
use roxmltree::{Document,Node,ParsingOptions};

mod contacts;
mod placements;
mod regions;

pub(super) const IPC_FORMAT: &str = "ipc2581_revc";

const NAMESPACE: &str = "http://webstds.ipc.org/2581";
const SAMPLE_LIMIT: usize = 16;
const MAX_XML_NODES: u32 = 200_000;
const PROFILE_ONLY: &str = "단일 보드의 직선 외곽을 대조하고 내부 절삭만 추가합니다. 적층·넷·홀·실장 등은 원문에 보존합니다.";
const REVIEW_ONLY: &str = "현재 지원하는 단일 보드의 닫힌 직선 프로파일이 없어 원문을 읽기만 합니다.";

type Point = [f64;2];

/// @brief XML 엔진 범위와 원래 중심선 변환의 소스 해시를 함께 보존한다.
pub(super) fn identity() -> Result<Value>
{
    let source = json!({"reader":sha256(include_bytes!("ipc.rs")),
        "trace":sha256(include_bytes!("manufacturing.rs")),"contacts":sha256(include_bytes!("ipc/contacts.rs")),
        "placements":sha256(include_bytes!("ipc/placements.rs")),"regions":sha256(include_bytes!("ipc/regions.rs")),
        "region_union":sha256(include_bytes!("manufacturing/regions.rs")),
        "polygon_validator":"geo-0.34.0","polygon_overlay":"i_overlay-9.2.1-i64","xml_engine":"roxmltree-0.21.2"});
    Ok(json!({"profile_id":"rfad.native-ipc2581c-parser/0.1","engine":"rust","entry_sha256":source["reader"],
        "source_sha256":canonical_hash(&source)?}))
}

/// @brief 압축에서 나온 한 XML 원문의 실제 확장자와 형식을 대조하고 보고서를 돌려준다.
pub(super) fn package(name: &str, raw: &[u8]) -> Result<Value>
{
    if name.rsplit_once('.').is_none_or(|(_,extension)| !extension.eq_ignore_ascii_case("xml"))
    {
        return Err(Error::Unsupported("압축에서 꺼낸 IPC-2581 Rev C XML 원문 하나를 선택하십시오."));
    }
    let data = read(raw)?;
    let losses = data["losses"].as_array().into_iter().flatten().map(|loss| {
        let mut loss = loss.clone();
        loss["path"] = json!(name);
        loss
    }).collect::<Vec<_>>();
    Ok(json!({"schema":"rfad.pcb-parse/0.1","format":IPC_FORMAT,"records":[{"path":name,"data":data}],
        "mapping":[],"losses":losses,"raw_preservation_required":true,"manufacturing_verified":false,"physics_verified":false}))
}

/// @brief 외부 선언을 읽지 않는 XML parser에 표준 네임스페이스와 Rev C를 적용한다.
fn read(raw: &[u8]) -> Result<Value>
{
    if raw.is_empty() || raw.len() as u64 > MAX_BYTES
    {
        return Err(Error::Resource("IPC-2581 원문 바이트가 읽기 상한을 벗어났습니다."));
    }
    let xml = std::str::from_utf8(raw).map_err(|_| Error::Unsupported("IPC-2581 Rev C의 UTF-8 XML 원문이 필요합니다."))?;
    let xml = xml.strip_prefix('\u{feff}').unwrap_or(xml);
    let options = ParsingOptions {allow_dtd:false,nodes_limit:MAX_XML_NODES,..ParsingOptions::default()};
    let document = Document::parse_with_options(xml,options).map_err(|error| match error {
        roxmltree::Error::DtdDetected => Error::Unsupported("DTD와 사용자 정의 엔티티가 있는 제조 XML을 지원하지 않습니다."),
        roxmltree::Error::NodesLimitReached => Error::Resource("IPC-2581 XML의 요소 수 상한을 초과했습니다."),
        _ => Error::Schema("IPC-2581 XML 문법을 읽을 수 없습니다."),
    })?;
    let root = document.root_element();
    if !tag(root,"IPC-2581") || root.attribute("revision") != Some("C")
    {
        return Err(Error::Unsupported("IPC-2581의 표준 네임스페이스와 Rev C 선언이 필요합니다."));
    }
    let ecad = one(root,"Ecad")?;
    let header = ecad.map(|item| one(item,"CadHeader")).transpose()?.flatten();
    let data = ecad.map(|item| one(item,"CadData")).transpose()?.flatten();
    let units = header.and_then(|item| item.attribute("units"));
    let scale = match units
    {
        Some("MILLIMETER") => 1.0,
        Some("INCH") => 25.4,
        Some("MICRON") => 0.001,
        _ if data.is_none() => 1.0,
        _ => return Err(Error::Unit("IPC-2581 PCB 원문에 명시한 mm, inch 또는 micron 단위가 필요합니다.")),
    };
    let steps: Vec<_> = data.into_iter().flat_map(|node| children(node,"Step")).collect();
    let layers: Vec<_> = data.into_iter().flat_map(|node| children(node,"Layer")).collect();
    let stackups: Vec<_> = data.into_iter().flat_map(|node| children(node,"Stackup")).collect();
    if steps.len() > 32 || layers.len() > 256 || stackups.len() > 32
        || stackups.iter().flat_map(|node| descendants(*node,"StackupLayer")).count() > 512
    {
        return Err(Error::Resource("IPC-2581 보드 정의, 층 또는 적층의 읽기 상한을 초과했습니다."));
    }
    let editable = if let [step] = steps.as_slice() { editable_profile(*step,scale)? } else { None };
    let traces = if editable.is_some() { editable_traces(steps[0],&layers,scale)? } else { Vec::new() };
    let filled = if editable.is_some()
    {
        regions::read(steps[0],&layers,scale)
    }
    else
    {
        Default::default()
    };
    let (parts,placements) = if editable.is_some()
    {
        let collected = contacts::read(root,steps[0],&layers,&stackups,scale);
        let placements = placements::read(root,steps[0],&layers,scale,&collected);
        (collected,placements)
    }
    else
    {
        (contacts::Contacts::default(),Vec::new())
    };
    let (code,mut message) = if !traces.is_empty()
    {
        ("ipc2581_partial_copper",format!("외곽과 절삭을 대조합니다. 층과 넷을 지정하면 둥근 직선 및 원호 동박 {}개를 반영합니다. 나머지 제조 정보는 원문에 보존합니다.",traces.len()))
    }
    else if editable.is_some()
    {
        ("ipc2581_profile_only",PROFILE_ONLY.to_owned())
    }
    else
    {
        ("ipc2581_review_only",REVIEW_ONLY.to_owned())
    };
    if !parts.pads.is_empty() || !parts.holes.is_empty() || !parts.stack.is_empty() || !placements.is_empty()
    {
        message.push_str(&format!(" 선택 가능한 원형 및 사각 패드 {}개, 원형 홀 {}개, 적층 {}개, 실장 위치 {}개.",
            parts.pads.len(),parts.holes.len(),parts.stack.len(),placements.len()));
    }
    if !filled.areas.is_empty() || filled.exclusion_count != 0
    {
        message.push_str(&format!(" 적용 가능한 채움 동박 {}개, 제외 {}건.",filled.areas.len(),filled.exclusion_count));
        for reason in &filled.reasons
        {
            message.push(' ');
            message.push_str(reason);
        }
    }
    let sections: BTreeSet<_> = root.children().filter(|item| item.is_element() && item.tag_name().namespace() == Some(NAMESPACE))
        .map(|item| item.tag_name().name()).collect();
    let layer_rows: Vec<_> = layers.iter().map(|node| fields(*node,&["name","layerFunction","side","polarity"])).collect();
    let stack_rows = stackups.iter().map(|node| {
        let rows = descendants(*node,"StackupLayer").map(|layer| {
            let mut info = fields(layer,&["layerOrGroupRef","sequence"]);
            info["thickness_mm"] = measure(Some(layer),"thickness",scale)?;
            Ok(info)
        }).collect::<Result<Vec<_>>>()?;
        Ok(json!({"name":node.attribute("name"),"thickness_mm":measure(Some(*node),"overallThickness",scale)?,"layers":rows}))
    }).collect::<Result<Vec<_>>>()?;
    let step_rows = steps.iter().map(|node| summarize_step(*node,scale)).collect::<Result<Vec<_>>>()?;
    let writer = one(root,"HistoryRecord")?.and_then(|item| item.attribute("software"));
    Ok(json!({"schema":"rfad.ipc2581-read/0.1","version":"C","units":units,"source_sha256":sha256(raw),
        "writer":writer,"sections":sections,"samples_per_step_limit":SAMPLE_LIMIT,"layers":layer_rows,"stackups":stack_rows,
        "steps":step_rows,"editable_profile":editable,"editable_traces":traces,
        "editable_regions":filled.areas,"region_exclusions":filled.exclusions,"region_exclusion_count":filled.exclusion_count,
        "editable_components":placements,"editable_pads":parts.pads,
        "editable_holes":parts.holes,"editable_stack":parts.stack,
        "losses":[{"code":code,"message":message,"raw_preserved":true}]}))
}

fn summarize_step(node: Node<'_,'_>, scale: f64) -> Result<Value>
{
    let features: Vec<_> = children(node,"LayerFeature").collect();
    let nets: Vec<_> = children(node,"LogicalNet").collect();
    let components: Vec<_> = children(node,"Component").collect();
    let repeats: Vec<_> = descendants(node,"StepRepeat").collect();
    let holes: Vec<_> = features.iter().flat_map(|feature| {
        descendants(*feature,"Hole").map(|hole| (feature.attribute("layerRef"),hole))
    }).collect();
    let mut plating = BTreeMap::new();
    for (_,hole) in &holes
    {
        *plating.entry(hole.attribute("platingStatus").unwrap_or("unspecified")).or_insert(0) += 1;
    }
    let placements = components.iter().take(SAMPLE_LIMIT).map(|component| {
        let location = one(*component,"Location")?;
        let transform = one(*component,"Xform")?;
        let mut placement = fields(*component,&["refDes","packageRef","layerRef","part","mountType"]);
        placement["x_mm"] = measure(location,"x",scale)?;
        placement["y_mm"] = measure(location,"y",scale)?;
        placement["rotation_deg"] = measure(transform,"rotation",1.0)?;
        placement["mirror"] = json!(transform.and_then(|item| item.attribute("mirror")));
        Ok(placement)
    }).collect::<Result<Vec<_>>>()?;
    let profile = one(node,"Profile")?.map(|profile| json!({"outer":children(profile,"Polygon").count(),
        "cutouts":children(profile,"Cutout").count()}));
    let hole_samples = holes.iter().take(SAMPLE_LIMIT).map(|(layer,hole)| {
        let mut info = fields(*hole,&["name","platingStatus"]);
        info["drill_layer_ref"] = json!(layer);
        info["diameter_mm"] = measure(Some(*hole),"diameter",scale)?;
        info["x_mm"] = measure(Some(*hole),"x",scale)?;
        info["y_mm"] = measure(Some(*hole),"y",scale)?;
        Ok(info)
    }).collect::<Result<Vec<_>>>()?;
    let repeat_examples: Vec<_> = repeats.iter().take(SAMPLE_LIMIT).map(|row| {
        let attrs: BTreeMap<_,_> = row.attributes().map(|attribute| {
            let name = attribute.namespace().map_or_else(|| attribute.name().to_owned(),
                |namespace| format!("{{{namespace}}}{}",attribute.name()));
            (name,attribute.value())
        }).collect();
        attrs
    }).collect();
    let net_examples: Vec<_> = nets.iter().take(SAMPLE_LIMIT).map(|net| net.attribute("name")).collect();
    Ok(json!({"name":node.attribute("name"),"logical_nets":nets.len(),"physical_nets":descendants(node,"PhyNet").count(),
        "components":components.len(),"holes":holes.len(),"hole_plating":plating,"slots":descendants(node,"SlotCavity").count(),
        "layer_features":features.len(),"profile":profile,"step_repeats":repeats.len(),"repeat_source_examples":repeat_examples,
        "net_examples":net_examples,"component_examples":placements,"hole_examples":hole_samples}))
}

/// @brief 명시한 단일 보드의 반복 없는 외곽 및 절삭만 후보 좌표로 내놓는다.
fn editable_profile(step: Node<'_,'_>, scale: f64) -> Result<Option<Value>>
{
    let Some(profile) = one(step,"Profile")? else
    {
        return Ok(None);
    };
    if step.attribute("type").unwrap_or("BOARD") != "BOARD" || descendants(step,"StepRepeat").next().is_some()
    {
        return Ok(None);
    }
    let boundaries: Vec<_> = children(profile,"Polygon").chain(children(profile,"Cutout")).collect();
    if children(profile,"Polygon").count() != 1 || boundaries.len() > 17 || element_children(profile).count() != boundaries.len()
    {
        return Ok(None);
    }
    let mut loops = Vec::new();
    for boundary in boundaries
    {
        let nodes: Vec<_> = element_children(boundary).take(66).collect();
        if !(4..=65).contains(&nodes.len()) || !tag(nodes[0],"PolyBegin")
            || nodes[1..].iter().any(|node| !tag(*node,"PolyStepSegment"))
        {
            return Ok(None);
        }
        let mut points = Vec::with_capacity(nodes.len());
        for node in nodes
        {
            let Some(point) = coordinates(node,["x","y"],scale)? else
            {
                return Ok(None);
            };
            points.push(point);
        }
        if points.pop() != points.first().copied() || points.iter().enumerate().any(|(index,point)| points[..index].contains(point))
        {
            return Ok(None);
        }
        loops.push(points);
    }
    Ok(Some(json!({"step":step.attribute("name"),"outer_mm":loops[0],"cutouts_mm":loops[1..]})))
}

fn editable_traces(step: Node<'_,'_>, layers: &[Node<'_,'_>], scale: f64) -> Result<Vec<Value>>
{
    let mut frequencies = BTreeMap::new();
    for layer in layers
    {
        *frequencies.entry(layer.attribute("name")).or_insert(0) += 1;
    }
    let selected: BTreeSet<_> = layers.iter().filter(|node| {
        frequencies.get(&node.attribute("name")) == Some(&1)
            && node.attribute("layerFunction") == Some("CONDUCTOR") && node.attribute("polarity") == Some("POSITIVE")
    }).filter_map(|node| node.attribute("name")).collect();
    let features: Vec<_> = children(step,"LayerFeature").collect();
    let excluded = negative_features(&features);
    let mut output = Vec::new();
    for (layer_index,feature) in features.into_iter().enumerate()
    {
        let Some(layer) = feature.attribute("layerRef").filter(|name| selected.contains(name) && !excluded.contains(name)) else
        {
            continue;
        };
        if !exact_attributes(feature,&["layerRef"])
        {
            continue;
        }
        for (set_index,group) in children(feature,"Set").enumerate()
        {
            if group.attributes().any(|item| item.namespace().is_some() || !matches!(item.name(),"net" | "polarity"))
                || children(group,"Xform").next().is_some()
            {
                continue;
            }
            let net = group.attribute("net").unwrap_or("");
            for (group_index,collection) in children(group,"Features").enumerate()
            {
                let Some(special) = only_child(collection).filter(|node| tag(*node,"UserSpecial")) else
                {
                    continue;
                };
                if collection.attributes().len() != 0 || special.attributes().len() != 0
                {
                    continue;
                }
                for (index,node) in element_children(special).enumerate()
                {
                    let source = format!("copper:{layer_index}:{set_index}:{group_index}:{index}");
                    if let Some(value) = read_trace(node,layer,net,source,scale)?
                    {
                        output.push(value);
                        if output.len() > 128
                        {
                            return Ok(Vec::new());
                        }
                    }
                }
            }
        }
    }
    Ok(output)
}

fn read_trace(node: Node<'_,'_>, layer: &str, net: &str, source: String, scale: f64) -> Result<Option<Value>>
{
    const LINE_ATTRS: &[&str] = &["startX","startY","endX","endY"];
    const ARC_ATTRS: &[&str] = &["startX","startY","endX","endY","centerX","centerY","clockwise"];
    let is_arc = tag(node,"Arc");
    if !(is_arc && exact_attributes(node,ARC_ATTRS) || tag(node,"Line") && exact_attributes(node,LINE_ATTRS))
    {
        return Ok(None);
    }
    let Some(desc) = only_child(node).filter(|item| tag(*item,"LineDesc") && exact_attributes(*item,&["lineEnd","lineWidth"])
        && item.attribute("lineEnd") == Some("ROUND")) else
    {
        return Ok(None);
    };
    let Some(start) = coordinates(node,["startX","startY"],scale)? else
    {
        return Ok(None);
    };
    let Some(end) = coordinates(node,["endX","endY"],scale)? else
    {
        return Ok(None);
    };
    let Some(width) = converted(desc,"lineWidth",scale)? else
    {
        return Ok(None);
    };
    let arc = if is_arc
    {
        let clockwise = match node.attribute("clockwise")
        {
            Some("true" | "1") => true,
            Some("false" | "0") => false,
            _ => return Ok(None),
        };
        let Some(center) = coordinates(node,["centerX","centerY"],scale)? else
        {
            return Ok(None);
        };
        Some((center,clockwise))
    }
    else
    {
        None
    };
    Ok(trace(Trace {layer,net,source,width,start,end,arc}))
}

fn tag(node: Node<'_,'_>, name: &str) -> bool
{
    node.has_tag_name((NAMESPACE,name))
}

/// @brief 같은 제조층에 음극성 객체가 섞인 범위를 변환 후보 전체에서 제외한다.
fn negative_features<'a,'i>(features: &[Node<'a,'i>]) -> BTreeSet<&'a str>
{
    features.iter().filter(|item| {
        item.descendants().any(|node| node.attribute("polarity").is_some_and(|polarity| polarity != "POSITIVE"))
    }).filter_map(|node| node.attribute("layerRef")).collect()
}

fn element_children<'a,'i>(node: Node<'a,'i>) -> impl Iterator<Item=Node<'a,'i>>
{
    node.children().filter(Node::is_element)
}

fn children<'a,'i>(node: Node<'a,'i>, name: &'static str) -> impl Iterator<Item=Node<'a,'i>>
{
    element_children(node).filter(move |item| tag(*item,name))
}

fn descendants<'a,'i>(node: Node<'a,'i>, name: &'static str) -> impl Iterator<Item=Node<'a,'i>>
{
    node.descendants().skip(1).filter(move |item| tag(*item,name))
}

fn one<'a,'i>(node: Node<'a,'i>, name: &'static str) -> Result<Option<Node<'a,'i>>>
{
    let mut items = children(node,name);
    let first = items.next();
    if items.next().is_some()
    {
        return Err(Error::Schema("XML의 단일 IPC-2581 요소가 반복됐습니다."));
    }
    Ok(first)
}

fn only_child<'a,'i>(node: Node<'a,'i>) -> Option<Node<'a,'i>>
{
    let mut items = element_children(node);
    items.next().filter(|_| items.next().is_none())
}

fn fields(node: Node<'_,'_>, names: &[&str]) -> Value
{
    Value::Object(names.iter().map(|name| ((*name).to_owned(),json!(node.attribute(*name)))).collect())
}

fn exact_attributes(node: Node<'_,'_>, names: &[&str]) -> bool
{
    node.attributes().len() == names.len() && names.iter().all(|name| node.attribute(*name).is_some())
}

fn coordinates(node: Node<'_,'_>, [x,y]: [&str;2], scale: f64) -> Result<Option<Point>>
{
    Ok(converted(node,x,scale)?.zip(converted(node,y,scale)?).map(|(x,y)| [x,y]))
}

fn converted(node: Node<'_,'_>, key: &str, scale: f64) -> Result<Option<f64>>
{
    node.attribute(key).map(|raw| finite(raw).map(|number| number*scale)).transpose()
}

fn measure(node: Option<Node<'_,'_>>, key: &str, scale: f64) -> Result<Value>
{
    let Some(raw) = node.and_then(|item| item.attribute(key)) else
    {
        return Ok(Value::Null);
    };
    Ok(json!({"source":raw,"converted":finite(raw)?*scale}))
}

fn finite(raw: &str) -> Result<f64>
{
    raw.trim().parse::<f64>().ok().filter(|value| value.is_finite() && value.abs() <= 1e9)
        .ok_or(Error::Schema("IPC-2581에서 선언한 실제 수치가 유효하지 않습니다."))
}

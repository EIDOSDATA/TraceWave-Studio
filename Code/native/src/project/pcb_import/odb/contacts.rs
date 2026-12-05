//! @brief ODB++의 표준 랜드, 관통 드릴의 도금과 실제 적층을 읽는다.

use super::syntax::{Layer,blocks,decimal,feature_polarity,get,known_feature_metadata,reference_index,rows,words};
use super::super::manufacturing::{Contacts,MAX_HOLES,MAX_PADS,Point,angle_remainder,number,point};
use super::{Archive,Result,folded,scale};
use serde_json::{Value,json};
use std::collections::{BTreeMap,BTreeSet};

#[derive(Clone,Copy)]
enum Shape
{
    Round(f64),
    Rectangle {size: Point,angle: f64},
}

struct Flash
{
    index: usize,
    center: Point,
    shape: Shape,
}

type PinGroups<'a> = BTreeMap<String,BTreeMap<(&'a str,usize),(&'a str,usize)>>;

/// @brief 양쪽 끝의 금속층, 실제 드릴 공구와 EDA 핀 그룹이 모두 있는 접촉 후보를 구성한다.
pub(super) fn inspect(archive: &mut Archive<'_>, base: &str, layers: &[Layer<'_>], eda: &str, info: &BTreeMap<&str,&str>)
    -> Result<Contacts>
{
    let mut by_row = BTreeMap::new();
    let mut names = BTreeSet::new();
    for layer in layers
    {
        let Some(row) = get(&layer.fields,"ROW").and_then(reference_index) else
        {
            return Ok(Contacts::default());
        };
        if layer.name.is_empty() || !names.insert(layer.name.as_str()) || by_row.insert(row,layer).is_some()
        {
            return Ok(Contacts::default());
        }
    }
    let ordered: Vec<_> = by_row.into_values().filter(|layer| layer.context == Some("BOARD") && !layer.name.contains('/')).collect();
    let conductors: Vec<_> = ordered.iter().filter(|layer| layer.kind == Some("SIGNAL")).map(|layer| layer.name.as_str()).collect();
    let span = conductors.first().zip(conductors.last()).filter(|(first,last)| first != last);
    let groups = pin_groups(eda);
    let kicad = info.get("SAVE_APP") == Some(&"KiCad EDA 10.0.8");
    let stack = if let Some(factor) = info.get("UNITS").and_then(|unit| scale(unit)) && kicad
    {
        stack_rows(archive,base,&ordered,factor)?
    }
    else
    {
        Vec::new()
    };
    let mut result = Contacts {stack,..Contacts::default()};
    for layer in ordered
    {
        if layer.polarity != Some("POSITIVE") || !matches!(layer.kind,Some("SIGNAL" | "DRILL"))
        {
            continue;
        }
        let dir = format!("{base}layers/{}/",layer.name);
        let path = format!("{dir}features");
        if !archive.has(&path)
        {
            continue;
        }
        let drill = layer.kind == Some("DRILL");
        let tools = if drill
        {
            let Some((&first,&last)) = span.filter(|(first,last)| through_span(layer,first,last)) else
            {
                continue;
            };
            let path = format!("{dir}tools");
            if !archive.has(&path)
            {
                continue;
            }
            let tools = drill_tools(&archive.read_text(&path)?,kicad);
            Some((tools,[first,last]))
        }
        else
        {
            None
        };
        let layer_groups = groups.get(layer.name.as_str());
        for flash in flashes(&archive.read_text(&path)?)
        {
            let terminal = if drill {"H"} else {"C"};
            let relation = layer_groups.and_then(|groups| groups.get(&(terminal,flash.index))).copied();
            let source = format!("contact:{}:{}",layer.name,flash.index);
            if let Some((tools,span)) = &tools
            {
                if let Some(row) = hole(&flash,&source,relation,tools,*span)
                {
                    result.holes.push(row);
                }
            }
            else if let Some((net,group)) = relation
            {
                result.pads.push(pad(&flash,&source,&layer.name,net,group));
            }
            if result.pads.len() > MAX_PADS || result.holes.len() > MAX_HOLES
            {
                return Ok(Contacts {stack:result.stack,..Contacts::default()});
            }
        }
    }
    result.connect_holes();
    Ok(result)
}

fn stack_rows(archive: &mut Archive<'_>, base: &str, ordered: &[&Layer<'_>], factor: f64) -> Result<Vec<Value>>
{
    if ordered.iter().any(|layer| !matches!(layer.kind,Some("SIGNAL" | "DIELECTRIC" | "SOLDER_MASK" | "SOLDER_PASTE"
        | "SILK_SCREEN" | "COMPONENT" | "DRILL")))
    {
        return Ok(Vec::new());
    }
    let mut result = Vec::new();
    for layer in ordered
    {
        let role = match layer.kind
        {
            Some("SIGNAL") => "conductor",
            Some("DIELECTRIC") => "dielectric",
            _ => continue,
        };
        let path = format!("{base}layers/{}/attrlist",layer.name);
        if !archive.has(&path)
        {
            return Ok(Vec::new());
        }
        let raw = archive.read_text(&path)?;
        let mut values = raw.lines().filter_map(|line| line.strip_prefix(".layer_dielectric="));
        let thickness = number(values.next(),factor).filter(|value| *value > 0.0 && values.next().is_none());
        if let Some(thickness) = thickness
        {
            result.push(json!({"layer":layer.name,"role":role,"thickness_mm":thickness}));
        }
        else
        {
            return Ok(Vec::new());
        }
    }
    Ok(result)
}

fn through_span(layer: &Layer<'_>, first: &str, last: &str) -> bool
{
    if layer.fields.contains_key("ADD_TYPE") && get(&layer.fields,"ADD_TYPE") != Some("")
    {
        return false;
    }
    let from = get(&layer.fields,"START_NAME").map(folded);
    let to = get(&layer.fields,"END_NAME").map(folded);
    matches!((from.as_deref(),to.as_deref()),(Some(a),Some(b)) if (a == first && b == last) || (a == last && b == first))
}

fn drill_tools(raw: &str, kicad: bool) -> Vec<(f64,&'static str)>
{
    let mut units = raw.lines().filter_map(|line| line.strip_prefix("UNITS="));
    let Some(unit) = units.next().filter(|_| units.next().is_none()).and_then(scale) else
    {
        return Vec::new();
    };
    // @brief KiCad 10.0.8의 FINISH_SIZE는 원문 좌표 단위이고 일반 원문은 mil 또는 μm다.
    let factor = if kicad {unit} else {unit/1000.0};
    blocks(raw,"TOOLS").into_iter().filter_map(|attrs| {
        let diameter = number(get(&attrs,"FINISH_SIZE"),factor).filter(|value| *value > 0.0)?;
        let plating = match get(&attrs,"TYPE")
        {
            Some("VIA" | "PLATED") => "plated",
            Some("NON_PLATED") => "unplated",
            _ => return None,
        };
        Some((diameter,plating))
    }).collect()
}

/// @brief EDA 핀·비아의 실제 줄 번호와 C·H 도형의 연결을 보존한다.
fn pin_groups(eda: &str) -> PinGroups<'_>
{
    let mut layers = Vec::new();
    let mut net = None;
    let mut group = None;
    let mut terminals = PinGroups::new();
    for (index,line) in eda.lines().enumerate()
    {
        match words(line).as_slice()
        {
            ["LYR",names @ ..] =>
            {
                let names: Vec<_> = names.iter().map(|name| folded(name)).collect();
                let distinct: BTreeSet<_> = names.iter().collect();
                if !layers.is_empty() || names.len() != distinct.len() || names.is_empty()
                {
                    return PinGroups::new();
                }
                layers = names;
            }
            ["NET",rest @ ..] =>
            {
                net = match rest
                {
                    [value] => Some(if *value == "$NONE$" {""} else {*value}),
                    _ => None,
                };
                group = None;
            }
            ["SNT",kind,..] => group = matches!(*kind,"TOP" | "VIA").then_some(index),
            ["SNT"] => group = None,
            ["PKG",..] => break,
            ["FID",kind @ ("C" | "H"),layer,feature] =>
            {
                if let (Some(group),Some(net)) = (group,net)
                {
                    let layer = reference_index(layer).and_then(|value| layers.get(value));
                    let (Some(layer),Some(feature)) = (layer,reference_index(feature)) else
                    {
                        return PinGroups::new();
                    };
                    let refs = terminals.entry(layer.clone()).or_default();
                    if refs.insert((*kind,feature),(net,group)).is_some()
                    {
                        return PinGroups::new();
                    }
                }
            }
            _ => {}
        }
    }
    terminals
}

fn flashes(text: &str) -> Vec<Flash>
{
    let mut factor = None;
    let mut symbols = BTreeMap::new();
    let mut declared = BTreeSet::new();
    let mut index = 0;
    let mut result = Vec::new();
    for row in rows(text)
    {
        let opcode = row[0];
        if let Some(unit) = opcode.strip_prefix("UNITS=")
        {
            if factor.is_some() || scale(unit).is_none()
            {
                return Vec::new();
            }
            factor = scale(unit);
        }
        else if let Some(id) = opcode.strip_prefix('$')
        {
            if let Some(factor) = factor
            {
                if !declared.insert(id)
                {
                    return Vec::new();
                }
                if let [_,name] = row.as_slice() && let Some(footprint) = shape(name,factor/1000.0)
                {
                    symbols.insert(id,footprint);
                }
            }
        }
        else if let Some(polarity) = feature_polarity(opcode)
        {
            if row.get(polarity) != Some(&"P")
            {
                return Vec::new();
            }
            if let Some(flash) = factor.and_then(|factor| flash(&row,index,factor,&symbols))
            {
                result.push(flash);
            }
            index += 1;
        }
        else if !known_feature_metadata(opcode)
        {
            return Vec::new();
        }
    }
    result
}

fn shape(symbol: &str, factor: f64) -> Option<Shape>
{
    if let Some(diameter) = symbol.strip_prefix('r').filter(|value| decimal(value))
    {
        return number(Some(diameter),factor).filter(|value| *value > 0.0).map(Shape::Round);
    }
    let (w,h) = symbol.strip_prefix("rect")?.split_once('x')?;
    if !decimal(w) || !decimal(h)
    {
        return None;
    }
    let size = point(Some(w),Some(h),factor).filter(|size| size.iter().all(|value| *value > 0.0))?;
    Some(Shape::Rectangle {size,angle:0.0})
}

fn flash(row: &[&str], index: usize, factor: f64, symbols: &BTreeMap<&str,Shape>) -> Option<Flash>
{
    let ["P",x,y,id,_,_,orientation,rest @ ..] = row else
    {
        return None;
    };
    if rest.len() > 1
    {
        return None;
    }
    let center = point(Some(x),Some(y),factor)?;
    let mut shape = *symbols.get(id)?;
    if let Shape::Rectangle {angle,..} = &mut shape
    {
        let degrees = match (*orientation,rest)
        {
            ("8" | "9",[value]) => number(Some(value),1.0)?,
            (code,[]) if code.len() == 1 && matches!(code,"0" | "1" | "2" | "3" | "4" | "5" | "6" | "7") =>
                (reference_index(code)? % 4) as f64*90.0,
            _ => return None,
        };
        // @brief 사각 중심 도형은 원문 X축 반사 종류에 따라 회전 부호를 보존한다.
        let reflected = matches!(*orientation,"0" | "1" | "2" | "3" | "8");
        *angle = angle_remainder(if reflected {-degrees} else {degrees});
    }
    Some(Flash {index,center,shape})
}

fn pad(flash: &Flash, source: &str, layer: &str, net: &str, group: usize) -> Value
{
    let mut row = json!({"source_id":source,"layer":layer,"net":net,"center_mm":flash.center,"group":group});
    match flash.shape
    {
        Shape::Round(diameter) => row["diameter_mm"] = json!(diameter),
        Shape::Rectangle {size,angle} =>
        {
            row["pad_shape"] = json!("rectangle");
            row["size_mm"] = json!(size);
            row["rotation_deg"] = json!(angle);
        }
    }
    row
}

fn hole(flash: &Flash, source: &str, relation: Option<(&str,usize)>, tools: &[(f64,&str)], span: [&str;2]) -> Option<Value>
{
    let Shape::Round(diameter) = flash.shape else
    {
        return None;
    };
    let matches: BTreeSet<_> = tools.iter().filter(|(size,_)| (size-diameter).abs() <= 1e-6).map(|(_,state)| *state).collect();
    let state = matches.first().copied().filter(|_| matches.len() == 1)?;
    if state == "plated" && relation.is_none()
    {
        return None;
    }
    Some(json!({"source_id":source,"center_mm":flash.center,"diameter_mm":diameter,"net":relation.map_or("",|(net,_)| net),
        "plating":state,"group":relation.map(|(_,group)| group),"span":span,"pads":[]}))
}

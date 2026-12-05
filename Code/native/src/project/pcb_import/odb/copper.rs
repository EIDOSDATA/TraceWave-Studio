//! @brief ODB++의 원래 EDA 층, 넷과 도형 순번으로 배선 및 채움 동박을 연결한다.

use super::{Archive,Result,folded,scale};
use super::super::manufacturing::{Point,Trace,point,trace};
use super::super::manufacturing::regions::{RegionInput,Regions};
use serde_json::Value;
use std::collections::{BTreeMap,BTreeSet};

const MAX_TRACES: usize = 128;
const MAX_RING: usize = 2049;
const AMBIGUOUS_LAYER: &str = "행렬에 같은 층 이름이 둘 이상 있어 도체층을 특정할 수 없습니다.";
const UNSUPPORTED_SURFACE: &str = "명시한 넷의 평면 참조, 단위 또는 양극성 도체층을 확인할 수 없습니다.";
const UNSUPPORTED_BOUNDARY: &str = "명시적으로 닫힌 직선 I 외곽 및 H 구멍만 적용합니다.";

type FeatureKey = (usize,usize);

struct Layer<'a>
{
    name: String,
    context: Option<&'a str>,
    kind: Option<&'a str>,
    polarity: Option<&'a str>,
}

#[derive(Default)]
struct NetReferences<'a>
{
    layers: BTreeMap<String,usize>,
    routes: BTreeMap<FeatureKey,&'a str>,
    planes: BTreeMap<FeatureKey,&'a str>,
}

struct Feature
{
    index: usize,
    polarity: usize,
}

#[derive(Default)]
struct Boundary
{
    loops: Vec<Vec<Point>>,
    ring: Option<Vec<Point>>,
    closed: bool,
}

#[derive(Default)]
pub(super) struct Copper
{
    pub traces: Vec<Value>,
    pub regions: Regions,
}

/// @brief 단일 보드의 양극성 원문에서 직접 연결한 편집 후보를 읽는다.
pub(super) fn inspect(archive: &mut Archive<'_>, base: &str, matrix: &str) -> Result<Copper>
{
    let eda_path = format!("{base}eda/data");
    let eda = if archive.has(&eda_path) {archive.read_text(&eda_path)?} else {String::new()};
    let refs = net_references(&eda);
    let definitions = layers(matrix);
    let mut counts = BTreeMap::new();
    for layer in &definitions
    {
        *counts.entry(layer.name.as_str()).or_insert(0usize) += 1;
    }
    let mut regions = RegionInput::default();
    let mut traces = Some(Vec::new());
    for layer in &definitions
    {
        if layer.context != Some("BOARD") || !matches!(layer.kind,Some("SIGNAL" | "POWER_GROUND" | "MIXED"))
            || layer.name.is_empty() || layer.name.contains('/')
        {
            continue;
        }
        let path = format!("{base}layers/{}/features",layer.name);
        if !archive.has(&path)
        {
            continue;
        }
        if counts[layer.name.as_str()] != 1
        {
            regions.omit(Some(&layer.name),&layer.name,AMBIGUOUS_LAYER);
            continue;
        }
        let features = archive.read_text(&path)?;
        let layer_index = refs.layers.get(&layer.name).copied();
        if let Some(all) = traces.as_mut() && layer.kind == Some("SIGNAL") && layer.polarity == Some("POSITIVE")
            && !refs.routes.is_empty()
        {
            all.extend(layer_traces(&features,&layer.name,|index| net_for(&refs.routes,layer_index,index)));
            if all.len() > MAX_TRACES
            {
                traces = None;
            }
        }
        layer_regions(&features,layer,|index| net_for(&refs.planes,layer_index,index),&mut regions);
    }
    Ok(Copper {traces:traces.unwrap_or_default(),regions:regions.finish()})
}

/// @brief 경계가 닫힌 layer 블록만 읽으며 같은 속성의 중복을 후보에서 제외한다.
fn layers(matrix: &str) -> Vec<Layer<'_>>
{
    let mut current = None;
    let mut definitions = Vec::new();
    for raw in matrix.lines()
    {
        let line = raw.trim();
        match line
        {
            "LAYER {" => current = Some(BTreeMap::new()),
            "}" =>
            {
                if let Some(attrs) = current.take()
                {
                    let value = |key| attrs.get(key).copied().flatten();
                    definitions.push(Layer {name:value("NAME").map(folded).unwrap_or_default(),context:value("CONTEXT"),
                        kind:value("TYPE"),polarity:value("POLARITY")});
                }
            }
            _ =>
            {
                if let Some(attrs) = current.as_mut() && let Some((name,value)) = line.split_once('=')
                {
                    attrs.entry(name).and_modify(|value| *value = None).or_insert(Some(value));
                }
            }
        }
    }
    definitions
}

/// @brief 배선과 평면의 구분 및 중복 원문 도형의 소유권을 확인한다.
fn net_references(eda: &str) -> NetReferences<'_>
{
    let mut output = NetReferences::default();
    let mut net = None;
    let (mut routed,mut plane) = (false,false);
    let (mut route_valid,mut plane_valid) = (true,true);
    let (mut route_claims,mut all_claims) = (BTreeSet::new(),BTreeSet::new());
    for row in rows(eda)
    {
        match row.as_slice()
        {
            ["LYR",names @ ..] =>
            {
                if names.is_empty() || !output.layers.is_empty()
                {
                    return NetReferences::default();
                }
                for (index,name) in names.iter().enumerate()
                {
                    if output.layers.insert(folded(name),index).is_some()
                    {
                        return NetReferences::default();
                    }
                }
            }
            ["NET",names @ ..] =>
            {
                net = match names { [value] => Some(if *value == "$NONE$" {""} else {*value}), _ => None };
                routed = false;
                plane = false;
            }
            ["SNT",rest @ ..] =>
            {
                routed = rest == ["TRC"];
                plane = rest == ["PLN","S","E","0"];
            }
            ["PKG",..] => break,
            ["FID","C",layer,index] =>
            {
                let key = reference_index(layer).filter(|index| *index < output.layers.len())
                    .zip(reference_index(index));
                if let Some(key) = key
                {
                    if !all_claims.insert(key)
                    {
                        plane_valid = false;
                    }
                    if routed && !route_claims.insert(key)
                    {
                        route_valid = false;
                    }
                    if let Some(net) = net
                    {
                        if routed
                        {
                            output.routes.insert(key,net);
                        }
                        if plane
                        {
                            output.planes.insert(key,net);
                        }
                    }
                }
                else
                {
                    plane_valid = false;
                    route_valid &= !routed;
                }
            }
            _ => {}
        }
    }
    if !route_valid
    {
        output.routes.clear();
    }
    if !plane_valid
    {
        output.planes.clear();
    }
    output
}

fn net_for<'a>(table: &BTreeMap<FeatureKey,&'a str>, layer: Option<usize>, index: usize) -> Option<&'a str>
{
    table.get(&(layer?,index)).copied()
}

fn reference_index(value: &str) -> Option<usize>
{
    if value.is_empty() || value.len() > 8 || !value.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    value.parse().ok()
}

fn rows(text: &str) -> impl Iterator<Item=Vec<&str>>
{
    text.lines().map(|line| line.split(';').next().unwrap_or_default().split_whitespace().collect::<Vec<_>>())
        .filter(|row| row.first().is_some_and(|opcode| !opcode.starts_with('#')))
}

fn feature_polarity(opcode: &str) -> Option<usize>
{
    match opcode
    {
        "L" => Some(6),
        "A" => Some(8),
        "P" => Some(4),
        "S" => Some(1),
        "T" | "B" => Some(5),
        _ => None,
    }
}

fn round_width(symbol: &str, factor: f64) -> Option<f64>
{
    let diameter = symbol.strip_prefix('r')?;
    let is_digits = |value: &str| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit());
    if !diameter.split_once('.').map_or_else(|| is_digits(diameter),|(a,b)| is_digits(a) && is_digits(b))
    {
        return None;
    }
    Some(diameter.parse::<f64>().ok()?*factor/1000.0)
}

/// @brief 양극성 층의 직접 배선 중 표준 원형 선폭과 유효한 원호만 반환한다.
fn layer_traces<'a>(features: &str, layer: &str, net: impl Fn(usize)->Option<&'a str>) -> Vec<Value>
{
    let mut factor = None;
    let mut symbols = BTreeMap::new();
    let mut index = 0;
    let mut result = Vec::new();
    for row in rows(features)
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
            if let [_,name] = row.as_slice() && let Some(width) = factor.and_then(|factor| round_width(name,factor))
            {
                symbols.insert(id,width);
            }
        }
        else if let Some(polarity) = feature_polarity(opcode)
        {
            let feature = Feature {index,polarity};
            index += 1;
            if row.get(polarity) != Some(&"P")
            {
                return Vec::new();
            }
            if let Some(item) = route(&row,&feature,layer,net(feature.index),factor,&symbols)
            {
                result.push(item);
                if result.len() > MAX_TRACES
                {
                    return Vec::new();
                }
            }
        }
        else if !opcode.starts_with(['@','&']) && !matches!(opcode,"F" | "OB" | "OS" | "OC" | "OE" | "SE")
        {
            return Vec::new();
        }
    }
    result
}

fn route(row: &[&str], feature: &Feature, layer: &str, net: Option<&str>, factor: Option<f64>,
    symbols: &BTreeMap<&str,f64>) -> Option<Value>
{
    let factor = factor?;
    let net = net?;
    let (start,end,arc) = match row
    {
        ["L",x,y,u,v,_,"P","0"] => (point(Some(x),Some(y),factor)?,point(Some(u),Some(v),factor)?,None),
        ["A",x,y,u,v,cx,cy,_,"P","0",direction @ ("Y" | "N")] => (point(Some(x),Some(y),factor)?,
            point(Some(u),Some(v),factor)?,Some((point(Some(cx),Some(cy),factor)?,*direction == "Y"))),
        _ => return None,
    };
    let width = *symbols.get(row[feature.polarity-1])?;
    trace(Trace {layer,net,source:format!("copper:{layer}:{}",feature.index),width,start,end,arc})
}

/// @brief 표면의 외곽과 절연 구멍을 다음 도형의 원래 순번까지 해석한다.
fn layer_regions<'a>(features: &str, layer: &'a Layer<'_>, net: impl Fn(usize)->Option<&'a str>, output: &mut RegionInput<'a>)
{
    let mut units = rows(features).filter_map(|row| row[0].strip_prefix("UNITS="));
    let unit = units.next().and_then(scale).filter(|_| units.next().is_none());
    let positive = layer.polarity == Some("POSITIVE") && rows(features).all(|row| {
        feature_polarity(row[0]).is_none_or(|index| row.get(index) == Some(&"P"))
    });
    let factor = unit.filter(|_| positive);
    let mut state = None;
    let mut index = 0;
    for row in rows(features)
    {
        if feature_polarity(row[0]).is_some()
        {
            store_surface(state.take(),&layer.name,output);
            if row[0] == "S"
            {
                let source = format!("region:{}:{index}",layer.name);
                if let Some(net) = net(index).filter(|value| !value.is_empty()) && factor.is_some() && row == ["S","P","0"]
                {
                    state = Some((source,net,Some(Boundary::default())));
                }
                else
                {
                    output.omit(Some(&layer.name),&source,UNSUPPORTED_SURFACE);
                }
            }
            index += 1;
        }
        else if let Some((_,_,boundary)) = state.as_mut() && let Some(current) = boundary
            && !current.extend(&row,factor.unwrap_or_default())
        {
            *boundary = None;
        }
    }
    store_surface(state,&layer.name,output);
}

fn store_surface<'a>(state: Option<(String,&'a str,Option<Boundary>)>, layer: &'a str, output: &mut RegionInput<'a>)
{
    if let Some((source,net,boundary)) = state
    {
        if let Some(boundary) = boundary.filter(|value| value.closed)
        {
            output.add(layer,net,source,boundary.loops);
        }
        else
        {
            output.omit(Some(layer),&source,UNSUPPORTED_BOUNDARY);
        }
    }
}

impl Boundary
{
    fn extend(&mut self, row: &[&str], factor: f64) -> bool
    {
        if self.closed
        {
            return false;
        }
        match (row,self.ring.as_mut())
        {
            (["OB",x,y,kind],None) if *kind == (if self.loops.is_empty() {"I"} else {"H"}) =>
            {
                self.ring = point(Some(x),Some(y),factor).map(|start| vec![start]);
                self.ring.is_some()
            }
            (["OS",x,y],Some(ring)) =>
            {
                let Some(next) = point(Some(x),Some(y),factor) else
                {
                    return false;
                };
                if ring.last() != Some(&next)
                {
                    if ring.len() >= MAX_RING
                    {
                        return false;
                    }
                    ring.push(next);
                }
                true
            }
            (["OE"],Some(_)) =>
            {
                let mut ring = self.ring.take().expect("동박 외곽의 시작점이 필요합니다.");
                if ring.len() < 4 || ring.pop() != ring.first().copied()
                {
                    return false;
                }
                self.loops.push(ring);
                true
            }
            (["SE"],None) if !self.loops.is_empty() =>
            {
                self.closed = true;
                true
            }
            _ => false,
        }
    }
}

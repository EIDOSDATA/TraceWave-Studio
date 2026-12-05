//! @brief 실제 접촉 그래프와 불확실 가능한 접촉을 구분하고 명시 비아 부착을 검사한다.

use super::boundary::{add, mul, norm, sub};
use super::geometry::{Footprint, mm};
use super::{Check, Report, id, rows};
use crate::{Error, Result};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const MAX_NEAR_PAIRS: usize = 4096;
const MAX_BOUNDARY_PAIRS: usize = 200000;

pub(super) struct Pair
{
    pub(super) left: usize,
    pub(super) right: usize,
    pub(super) distance: f64,
    pub(super) location: [f64; 2],
    pub(super) uncertain: bool,
}

pub(super) struct Contacts<'a>
{
    indices: BTreeMap<&'a str,usize>,
    actual: Components,
    possible: Components,
    pub(super) pairs: Vec<Pair>,
}

struct Components
{
    parents: Vec<usize>,
    ranks: Vec<usize>,
}

impl Components
{
    fn new(size: usize) -> Self
    {
        Self {parents:(0..size).collect(),ranks:vec![0;size]}
    }

    fn root(&mut self, mut index: usize) -> usize
    {
        while self.parents[index] != index
        {
            self.parents[index] = self.parents[self.parents[index]];
            index = self.parents[index];
        }
        index
    }

    fn join(&mut self, left: usize, right: usize)
    {
        let (mut left,mut right) = (self.root(left),self.root(right));
        if left == right
        {
            return;
        }
        if self.ranks[left] < self.ranks[right]
        {
            std::mem::swap(&mut left,&mut right);
        }
        self.parents[right] = left;
        if self.ranks[left] == self.ranks[right]
        {
            self.ranks[left] += 1;
        }
    }
}

impl Contacts<'_>
{
    fn connect(&mut self, left: usize, right: usize)
    {
        self.actual.join(left,right);
        self.possible.join(left,right);
    }

    pub(super) fn expected(&mut self, document: &Value, report: &mut Report<'_>) -> Result<()>
    {
        for row in rows(&document["connections"])
        {
            let ids = &row["object_ids"];
            let left = ids[0].as_str().and_then(|key| self.indices.get(key)).copied();
            let right = ids[1].as_str().and_then(|key| self.indices.get(key)).copied();
            let Some((left,right)) = left.zip(right) else
            {
                report.unevaluated();
                continue;
            };
            let connected = self.actual.root(left) == self.actual.root(right);
            if !connected && self.possible.root(left) == self.possible.root(right)
            {
                report.unevaluated();
            }
            else if connected != (row["kind"] == "connected")
            {
                let rule = format!("expected_{}",row["kind"].as_str().unwrap_or_default());
                report.failed(Check::new(&rule,"기대 연결과 실제 도체 성분을 비교했습니다. 기생 도체의 RF 결합은 별도입니다.",
                    rows(ids).iter().filter_map(Value::as_str).collect(),vec![format!("connections.{}",id(row))])
                    .sources(row["source_refs"].clone()).details(json!({"connection_id":row["id"]})))?;
            }
        }
        Ok(())
    }
}

struct Layers<'a>
{
    document: &'a Value,
    by_id: BTreeMap<&'a str,&'a Value>,
}

impl<'a> Layers<'a>
{
    fn read(document: &'a Value) -> Self
    {
        let by_id = rows(&document["stackup"]).iter().map(|row| (id(row),row)).collect();
        Self {document,by_id}
    }

    fn range(&self, layer: &Value) -> Option<(f64,f64)>
    {
        let layer = self.by_id.get(layer.as_str()?)?;
        let z = mm(self.document,&layer["z_min"])?;
        let thickness = mm(self.document,&layer["thickness"])?;
        Some((z,z+thickness))
    }

    fn may_contact(&self, a: &Value, b: &Value) -> Option<bool>
    {
        if a == b
        {
            return Some(true);
        }
        let ((a_low,a_high),(b_low,b_high)) = self.range(a).zip(self.range(b))?;
        Some(a_low.max(b_low) <= a_high.min(b_high))
    }
}

pub(super) fn contacts<'a>(document: &Value, shapes: &[Footprint<'a>], unknown: &[&'a str],
    clearance: f64, report: &mut Report<'_>) -> Result<Contacts<'a>>
{
    let count = shapes.len()+unknown.len();
    let mut contacts = Contacts {
        indices:shapes.iter().map(|shape| id(shape.source)).chain(unknown.iter().copied())
            .enumerate().map(|(index,key)| (key,index)).collect(),
        actual:Components::new(count),possible:Components::new(count),pairs:Vec::new(),
    };
    let mut order: Vec<_> = (0..shapes.len()).collect();
    order.sort_by(|&left,&right| shapes[left].bounds[0].total_cmp(&shapes[right].bounds[0])
        .then_with(|| id(shapes[left].source).cmp(id(shapes[right].source))));
    let drill: Vec<_> = order.iter().filter_map(|&index| shapes[index].via()).collect();
    let layers = Layers::read(document);
    let (mut tested,mut budget) = (0,MAX_BOUNDARY_PAIRS);
    for (offset,&left) in order.iter().enumerate()
    {
        let a = &shapes[left];
        for &right in &order[offset+1..]
        {
            let b = &shapes[right];
            let guard = a.guard.max(b.guard);
            let padding = clearance+guard;
            if b.bounds[0] > a.bounds[2]+padding
            {
                break;
            }
            if a.bounds[1].max(b.bounds[1]) > a.bounds[3].min(b.bounds[3])+padding
            {
                continue;
            }
            if tested >= MAX_NEAR_PAIRS
            {
                return Err(Error::Resource("기본 DRC 근접쌍 예산 4096개를 초과했습니다."));
            }
            tested += 1;
            let (a_source,b_source) = (a.source,b.source);
            let witness = a.separation(b,&mut budget)?;
            let location = mul(add(witness.left,witness.right),0.5);
            let drilled = drill.iter().any(|via| norm(sub(location,via.center)) <= via.radius);
            let same_layer = a_source["layer_id"] == b_source["layer_id"];
            let via_pair = a_source["kind"] == "via" || b_source["kind"] == "via";
            let height = if via_pair {None} else {layers.may_contact(&a_source["layer_id"],&b_source["layer_id"])};
            let mut uncertain = false;
            if witness.distance <= guard && height != Some(false)
            {
                if via_pair || drilled || witness.distance > 0.0 || height.is_none()
                {
                    uncertain = true;
                    contacts.possible.join(left,right);
                    let explicit = (a_source["kind"] == "via" && rows(&a_source["pad_ids"]).contains(&b_source["id"]))
                        || (b_source["kind"] == "via" && rows(&b_source["pad_ids"]).contains(&a_source["id"]));
                    if !explicit
                    {
                        report.unevaluated();
                    }
                }
                else
                {
                    contacts.connect(left,right);
                    if a_source["net_id"].is_null() || b_source["net_id"].is_null()
                    {
                        report.unevaluated();
                    }
                    else if a_source["net_id"] != b_source["net_id"]
                    {
                        let ids = vec![id(a_source),id(b_source)];
                        let paths = ids.iter().map(|key| format!("geometry.{key}")).collect();
                        report.failed(Check::new("different_net_short","다른 net의 도체가 실제로 접합니다.",ids,paths)
                            .measured(0.0).limit_value(0.0).location(Some(location)))?;
                    }
                }
            }
            if same_layer && !via_pair
            {
                contacts.pairs.push(Pair {left,right,distance:witness.distance,location,uncertain:uncertain || drilled});
            }
        }
    }
    if !unknown.is_empty()
    {
        let unresolved = shapes.len();
        for index in 0..count
        {
            contacts.possible.join(unresolved,index);
        }
    }
    Ok(contacts)
}

#[derive(Default)]
pub(super) struct ViaMeasure
{
    pub(super) tool: Option<f64>,
    pub(super) ring: Option<f64>,
    pub(super) aspect: Option<f64>,
}

pub(super) fn vias<'a>(document: &Value, shapes: &[Footprint<'a>], contacts: &mut Contacts<'a>, report: &mut Report<'_>)
    -> Result<BTreeMap<&'a str,ViaMeasure>>
{
    let layers = Layers::read(document);
    let mut measures = BTreeMap::new();
    for (index,shape) in shapes.iter().enumerate()
    {
        let Some(barrel) = shape.via() else
        {
            continue;
        };
        let source = shape.source;
        let identity = id(source);
        let field = format!("geometry.{identity}");
        let pads_field = format!("{field}.pad_ids");
        let span = layers.range(&source["layer_id"]).zip(layers.range(&source["end_layer_id"]))
            .map(|((low,_),(_,high))| (low,high));
        match span
        {
            Some((low,high)) if high <= low =>
            {
                report.failed(Check::new("via_span","실제 도체층 z/thickness의 비아 범위를 검사합니다.",
                    vec![identity],vec![field.clone()]).measured(high-low).limit_value(0.0).location(Some(barrel.center)))?;
            }
            None => report.unevaluated(),
            _ => (),
        }
        let tool = mm(document,&source["tool_hole_diameter"]);
        let outer = 2.0*barrel.radius;
        match tool
        {
            Some(tool) if (tool-outer).abs() > shape.guard =>
            {
                report.failed(Check::new("via_tool_relation","공구 드릴과 finished hole + 2*plating 관계를 검사합니다. 자동 보정하지 않습니다.",
                    vec![identity],vec![format!("{field}.tool_hole_diameter")]).measured(tool)
                    .limit_value(outer).location(Some(barrel.center)))?;
            }
            None => report.unevaluated(),
            _ => (),
        }
        let mut attached = BTreeSet::new();
        let mut rings = Vec::new();
        let mut unresolved = false;
        let pads = rows(&source["pad_ids"]);
        for pad in pads
        {
            let pad_id = pad.as_str().unwrap_or_default();
            let index_pad = contacts.indices.get(pad_id).copied();
            let Some((index_pad,pad)) = index_pad.and_then(|index| shapes.get(index).map(|pad| (index,pad))) else
            {
                rings.push(None);
                unresolved = true;
                report.unevaluated();
                continue;
            };
            let margin = pad.edges.iter().map(|edge| edge.from_point(barrel.center).distance).fold(f64::INFINITY,f64::min);
            let inside = pad.contains(barrel.center);
            let signed_margin = if inside {margin} else {-margin};
            rings.push(tool.map(|tool| signed_margin-tool/2.0));
            let Some(((start,end),(z,top))) = span.zip(layers.range(&pad.source["layer_id"])) else
            {
                unresolved = true;
                report.unevaluated();
                continue;
            };
            if start <= z && top <= end && inside && margin > barrel.radius
            {
                contacts.connect(index,index_pad);
                attached.insert(pad.source["layer_id"].as_str());
                if source["net_id"].is_null() || pad.source["net_id"].is_null()
                {
                    report.unevaluated();
                }
                else if source["net_id"] != pad.source["net_id"]
                {
                    report.failed(Check::new("different_net_short","실제 부착된 비아와 pad의 net이 다릅니다.",
                        vec![identity,pad_id],vec![pads_field.clone()]))?;
                }
            }
            else
            {
                report.failed(Check::new("via_pad_attachment","명시적 pad의 실제 barrel 피복과 층 높이를 검사합니다.",
                    vec![identity,pad_id],vec![pads_field.clone(),format!("geometry.{pad_id}")])
                    .measured(signed_margin-barrel.radius).limit_value(0.0).location(Some(barrel.center)))?;
            }
        }
        let endpoints_attached = ["layer_id","end_layer_id"].iter().all(|key| attached.contains(&source[*key].as_str()));
        if pads.is_empty() || (!endpoints_attached && (span.is_none() || unresolved))
        {
            report.unevaluated();
        }
        else if !endpoints_attached
        {
            report.failed(Check::new("via_endpoint_pads","양 끝 도체층에 실제 부착된 명시적 pad가 필요합니다.",
                vec![identity],vec![pads_field]))?;
        }
        let ring = (!rings.is_empty() && rings.iter().all(Option::is_some))
            .then(|| rings.into_iter().flatten().fold(f64::INFINITY,f64::min));
        let aspect = span.zip(tool.filter(|tool| *tool > 0.0)).map(|((low,high),tool)| (high-low)/tool);
        measures.insert(identity,ViaMeasure {tool,ring,aspect});
    }
    Ok(measures)
}

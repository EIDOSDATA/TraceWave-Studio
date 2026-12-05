//! @brief IPC에서 직접 지정한 양극성 좌표 경계와 절연 구멍을 대응한다.

use super::*;
use crate::project::pcb_import::manufacturing::{point,regions::{RegionInput,Regions}};
use std::collections::HashSet;

/// @brief 명시한 도체층과 넷에 속하는 닫힌 직선 Contour만 합집합 입력으로 사용한다.
pub(super) fn read(step: Node<'_,'_>, layers: &[Node<'_,'_>], scale: f64) -> Regions
{
    let mut names = BTreeMap::new();
    for layer in layers.iter().filter(|node| node.attribute("layerFunction") == Some("CONDUCTOR"))
    {
        let name = layer.attribute("name");
        let (count,positive) = names.entry(name).or_insert((0,false));
        *count += 1;
        *positive = layer.attribute("polarity") == Some("POSITIVE");
    }
    let features: Vec<_> = children(step,"LayerFeature").collect();
    let excluded = negative_features(&features);
    let mut input = RegionInput::default();
    for (fi,feature) in features.into_iter().enumerate()
    {
        let layer = feature.attribute("layerRef");
        let Some(&(count,positive)) = names.get(&layer) else
        {
            continue;
        };
        let enabled = count == 1 && positive && layer.is_some_and(|layer| !excluded.contains(layer))
            && exact_attributes(feature,&["layerRef"]);
        for (si,group) in children(feature,"Set").enumerate()
        {
            let net = group.attribute("net").filter(|name| !name.is_empty());
            let group_enabled = enabled && group.attributes().all(|field| field.namespace().is_none() && matches!(field.name(),"net" | "polarity"))
                && descendants(group,"Xform").next().is_none();
            let direct: HashSet<_> = children(group,"Features").filter(|collection| collection.attributes().len() == 0)
                .filter_map(only_child).filter(|node| tag(*node,"UserSpecial") && node.attributes().len() == 0)
                .flat_map(|node| children(node,"Contour")).map(|node| node.id()).collect();
            for (ci,node) in descendants(group,"Contour").enumerate()
            {
                let source = format!("region:{fi}:{si}:{ci}");
                let (Some(layer),Some(net)) = (layer,net.filter(|_| group_enabled && direct.contains(&node.id()))) else
                {
                    input.omit(layer,&source,"도체층/넷/양극성 또는 직접 배치된 경계를 확정할 수 없습니다.");
                    continue;
                };
                if let Some(loops) = contours(node,scale)
                {
                    input.add(layer,net,source,loops);
                }
                else
                {
                    input.omit(Some(layer),&source,"명시적으로 닫힌 직선 외곽과 절연 구멍만 적용합니다.");
                }
            }
        }
    }
    input.finish()
}

fn contours(node: Node<'_,'_>, scale: f64) -> Option<Vec<Vec<Point>>>
{
    if node.attributes().len() != 0
    {
        return None;
    }
    let mut loops = element_children(node);
    let outer = loops.next().filter(|ring| tag(*ring,"Polygon"))?;
    let mut rings = vec![boundary(outer,scale)?];
    for hole in loops
    {
        if !tag(hole,"Cutout")
        {
            return None;
        }
        rings.push(boundary(hole,scale)?);
    }
    Some(rings)
}

fn boundary(node: Node<'_,'_>, scale: f64) -> Option<Vec<Point>>
{
    if node.attributes().len() != 0
    {
        return None;
    }
    let mut children = element_children(node);
    let start = children.next().filter(|point| tag(*point,"PolyBegin"))?;
    let mut points = vec![coordinate(start,scale)?];
    for child in children
    {
        if !tag(child,"PolyStepSegment")
        {
            return None;
        }
        let next = coordinate(child,scale)?;
        if points.last() != Some(&next)
        {
            points.push(next);
        }
        if points.len() > 2049
        {
            return None;
        }
    }
    if points.len() < 4 || points.pop() != points.first().copied()
    {
        return None;
    }
    Some(points)
}

fn coordinate(node: Node<'_,'_>, scale: f64) -> Option<Point>
{
    if !exact_attributes(node,&["x","y"]) || element_children(node).next().is_some()
    {
        return None;
    }
    point(node.attribute("x"),node.attribute("y"),scale)
}

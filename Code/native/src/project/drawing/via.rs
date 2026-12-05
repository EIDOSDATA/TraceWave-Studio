//! @brief 봉인된 비아의 실제 가공 지름, 도금 벽과 통과 층을 계산한다.

use super::{Edge, Point, edges, rows};
use crate::{Error, Result};
use serde_json::Value;

const TOLERANCE_MM: f64 = 1e-6;

pub(super) struct Via<'a>
{
    pub source: &'a Value,
    pub shape: &'a Value,
    pub height: [f64;2],
    first: u64,
    last: u64,
    center: Point,
    outside: f64,
    loops: [[Edge;1];2],
}

impl Via<'_>
{
    /// @brief 시작과 끝의 적층 순서 사이에 있는 층만 실제 비아가 지난다.
    pub(super) fn crosses(&self, layer: &Value) -> bool
    {
        layer["order"].as_u64().is_some_and(|order| (self.first..=self.last).contains(&order))
    }

    pub(super) fn loops(&self) -> [&[Edge];2]
    {
        [&self.loops[0],&self.loops[1]]
    }

    pub(super) fn name(&self) -> &str
    {
        self.shape["label"].as_str().unwrap_or_default()
    }
}

/// @brief 가공 지름을 임의로 채우지 않고 완성 구멍과 실제 도금 외벽을 투영한다.
pub(super) fn read<'a>(document: &Value, geometry: &'a [Value], shapes: &'a [Value], outline: &[Edge]) -> Result<Vec<Via<'a>>>
{
    let layers = rows(&document["stackup"])?;
    let frame = &document["frames"]["board"]["id"];
    let mut vias = Vec::<Via<'_>>::new();
    for source in geometry.iter().filter(|row| row["kind"] == "via" && row["include_in_export"] == true && row["role"] != "keepout")
    {
        if &source["frame_id"] != frame || source["fill"] != "none"
        {
            return Err(Error::Unsupported("기판 좌표계에 있고 내부를 채우지 않은 도금 비아를 지원합니다."));
        }
        let shape = shapes.iter().find(|row| row["id"] == source["id"])
            .ok_or(Error::Geometry("비아의 중심 또는 봉인 적층을 확인할 수 없습니다."))?;
        let center = edges::point(&shape["center"])?;
        let radius = edges::positive(&shape["finished_hole_diameter"])?/2.0;
        let outside = radius+edges::positive(&shape["plating_thickness"])?;
        if !edges::inside(outline,center) || outline.iter().any(|edge| edge.distance(center) <= outside+TOLERANCE_MM)
        {
            return Err(Error::Geometry("비아의 가공 외벽이 기판의 외곽 안에 완전히 들어가야 합니다."));
        }
        let tool = crate::inspection::length_mm(document,&source["tool_hole_diameter"])?;
        if tool.is_some_and(|tool| (tool-2.0*outside).abs() > TOLERANCE_MM)
        {
            return Err(Error::Geometry("비아의 공구 지름이 완성 구멍과 도금 두께에 맞지 않습니다."));
        }
        let ends = ["layer_id","end_layer_id"].map(|key| {
            layers.iter().find(|layer| layer["role"] == "conductor" && layer["id"] == source[key])
                .ok_or(Error::Connectivity("비아의 양단 도체층을 확인할 수 없습니다."))
        });
        let [a,b] = ends;
        let order = |layer: &Value| layer["order"].as_u64().ok_or(Error::Integrity("비아에 연결된 층의 순서가 없습니다."));
        let (a,b) = (a?,b?);
        let [first,last] = if order(a)? < order(b)? {[a,b]} else {[b,a]};
        let length = |layer: &Value, field| crate::inspection::length_mm(document,&layer[field])?
            .ok_or(Error::Geometry("비아에 연결된 층의 높이 또는 두께가 미정입니다."));
        let [first_order,last_order] = [order(first)?,order(last)?];
        if first_order == last_order
        {
            return Err(Error::Connectivity("비아의 양단은 서로 다른 도체층이어야 합니다."));
        }
        if vias.iter().any(|via| first_order <= via.last && via.first <= last_order
            && (via.center[0]-center[0]).hypot(via.center[1]-center[1]) <= via.outside+outside+TOLERANCE_MM)
        {
            return Err(Error::Unsupported("같은 층을 지나는 비아의 가공 경계가 접하거나 겹칩니다."));
        }
        vias.push(Via {source,shape,height:[length(first,"z_min")?,length(last,"z_min")?+length(last,"thickness")?],
            first:first_order,last:last_order,center,outside,
            loops:[[edges::arc(center,outside,0.0,360.0)],[edges::arc(center,radius,0.0,360.0)]]});
    }
    Ok(vias)
}

/// @brief 재료 안에 완전히 들어가는 비아에서 실제 가공 외벽만큼 재료를 뺀다.
pub(super) fn drill(mut loops: Vec<Vec<Edge>>, vias: &[Via<'_>], layer: &Value) -> Result<Vec<Vec<Edge>>>
{
    for via in vias.iter().filter(|via| via.crosses(layer))
    {
        if loops.iter().flatten().any(|edge| edge.distance(via.center) <= via.outside+TOLERANCE_MM)
        {
            return Err(Error::Unsupported("비아 가공 외벽이 재료의 경계를 가로지르거나 접합니다."));
        }
        if !loops.iter().filter(|boundary| edges::inside(boundary,via.center)).count().is_multiple_of(2)
        {
            loops.push(via.loops[0].to_vec());
        }
    }
    Ok(loops)
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 비아가 지나는 층만 가공하고 맞닿는 경계에서는 빈 구멍을 만들지 않는다.
    #[test]
    fn drilling_respects_the_saved_span()
    {
        let center = [1.0,1.0];
        let via = Via {source:&Value::Null,shape:&Value::Null,height:[0.0,1.0],first:1,last:3,center,outside:0.35,
            loops:[[edges::arc(center,0.35,0.0,360.0)],[edges::arc(center,0.3,0.0,360.0)]]};
        let interior = vec![edges::polygon(&[[0.0,0.0],[2.0,0.0],[2.0,2.0],[0.0,2.0]])];
        let touching = vec![edges::polygon(&[[0.7,0.0],[2.0,0.0],[2.0,2.0],[0.7,2.0]])];
        assert_eq!(drill(interior.clone(),std::slice::from_ref(&via),&json!({"order":0})).unwrap().len(),1);
        assert_eq!(drill(interior,std::slice::from_ref(&via),&json!({"order":2})).unwrap().len(),2);
        assert!(matches!(drill(touching,&[via],&json!({"order":2})),Err(Error::Unsupported(_))));
    }
}

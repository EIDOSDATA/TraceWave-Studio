//! @brief 대화식 배선의 기판 외곽, 실제 간격 및 층별 금지 영역을 검토한다.

use super::{Board,Footprint,rows};
use crate::project::design_edit::copper;
use crate::{Error,Result};
use serde_json::{Value,json};
use std::collections::BTreeMap;

pub(in crate::project) const BUDGET: usize = 200_000;

/// @brief 선택한 시작점이 지정된 도체의 실제 면적 위에 있는지 검사한다.
pub(in crate::project) fn validate_seed(document: &Value, seed: &Value, point: [f64;2]) -> Result<()>
{
    let source = Footprint::read_geometry(document,seed,None)?;
    if !source.contains(point) && source.edges.iter().all(|edge| edge.from_point(point).distance > source.guard)
    {
        return Err(Error::Conflict("첫 배선점을 선택 도체 위에 지정하세요.").at_field("points"));
    }
    Ok(())
}

fn flag(row: &Value) -> &'static str
{
    match row["kind"].as_str()
    {
        Some("pad") => "pads",
        Some("via") => "vias",
        _ => "tracks",
    }
}

fn geometry_on_layer(document: &Value, row: &Value, layer: &Value) -> bool
{
    copper::on_layer(document,row,layer)
}

fn others<'a>(document: &'a Value, seed: &Value, layer: &Value) -> Result<Vec<Footprint<'a>>>
{
    let active = copper::active(document).map(|(owner,_)| owner).collect::<std::collections::BTreeSet<_>>();
    rows(&document["geometry"]).iter().filter(|row|
        row["net_id"] != seed["net_id"] && geometry_on_layer(document,row,layer) &&
        !active.contains(copper::owner_of(document,row["id"].as_str().unwrap_or_default())))
        .map(|row| {
            if row["frame_id"] != seed["frame_id"]
            {
                return Err(Error::Conflict("다른 넷의 도체를 기판 좌표계에 배치한 뒤 간격을 검사하세요.").at_field("frame_id"));
            }
            Footprint::read_geometry(document,row,None)
        }).collect()
}

fn prohibited<'a>(document: &'a Value, layer: &Value, flag: &str) -> Result<Vec<Footprint<'a>>>
{
    let keepouts = rows(&document["pcb"]["keepouts"]).iter().filter(|row|
        row["prohibit"][flag] == true && (row["all_conductor_layers"] == true || rows(&row["layer_ids"]).contains(layer)));
    let mechanical = rows(&document["board"]["cutouts"]).iter().chain(rows(&document["pcb"]["holes"]));
    let mut shapes = Vec::new();
    for (row,is_keepout) in keepouts.map(|row| (row,true)).chain(mechanical.map(|row| (row,false)))
    {
        if row["frame_id"] != document["board"]["frame_id"]
        {
            let message = if is_keepout
            {
                "기판과 다른 좌표계의 금지 영역 위치를 먼저 확인하세요."
            }
            else
            {
                "기판과 다른 좌표계의 기계 가공 위치를 먼저 확인하세요."
            };
            return Err(Error::Conflict(message).at_field("frame_id"));
        }
        shapes.push(Footprint::from_pcb_feature(document,row,&row["shape"])?);
    }
    Ok(shapes)
}

fn format_mm(value: f64) -> String
{
    let scientific = format!("{value:.5e}");
    let Some((mantissa,power)) = scientific.split_once('e')
    else
    {
        return scientific;
    };
    let exponent = power.parse::<i32>().unwrap_or_default();
    if !(-4..6).contains(&exponent)
    {
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        return format!("{mantissa}e{exponent:+03}");
    }
    let decimals = (5-exponent).max(0) as usize;
    let value = format!("{value:.decimals$}");
    if decimals == 0
    {
        value
    }
    else
    {
        value.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

/// @brief 배선과 층 전환 부품을 같은 경계 계산기로 검토한다.
pub(in crate::project) fn validate(document: &Value, seed: &Value, items: &[(usize,Value)], clearance: f64, budget: &mut usize) -> Result<()>
{
    let board = Board::read(document).ok_or(Error::Geometry("배선의 기판 외곽과 치수를 먼저 지정하세요.").at_field("board"))?;
    let mut metals = rows(&document["stackup"]).iter().filter(|row| row["role"] == "conductor").collect::<Vec<_>>();
    metals.sort_by_key(|row| row["order"].as_u64());
    let mut geometry = BTreeMap::new();
    let mut restrictions = BTreeMap::new();
    for (index,row) in items
    {
        let shape = Footprint::read_geometry(document,row,None)?;
        let margin = board.clearance(&shape).ok_or(Error::Geometry("배선의 기판 외곽과 치수를 먼저 지정하세요.").at_field("board"))?.0;
        if margin < -shape.guard
        {
            return Err(Error::Diagnostic {code:"E_GEOMETRY",message:"배선이 기판 외곽을 벗어납니다.",
                details:json!({"field_path":"points","message_ko":format!("배선 {index}구간이 기판 외곽을 벗어납니다.")})});
        }
        let flag = flag(row);
        for metal in metals.iter().filter(|layer| geometry_on_layer(document,row,&layer["id"]))
        {
            let layer = &metal["id"];
            let key = layer.as_str().unwrap_or_default();
            if !geometry.contains_key(key)
            {
                geometry.insert(key,others(document,seed,layer)?);
            }
            if !restrictions.contains_key(&(key,flag))
            {
                restrictions.insert((key,flag),prohibited(document,layer,flag)?);
            }
            for obstacle in geometry[key].iter().chain(&restrictions[&(key,flag)])
            {
                let gap = shape.separation(obstacle,budget)?.distance;
                let guard = shape.guard.max(obstacle.guard);
                if gap <= guard || gap+guard < clearance
                {
                    let visible_name = if obstacle.source.get("plating").is_some() || obstacle.source.get("shape").is_some()
                        && obstacle.source.get("prohibit").is_none()
                    {
                        None
                    }
                    else
                    {
                        obstacle.source["name"].as_str()
                    };
                    let name = visible_name.or_else(|| obstacle.source["id"].as_str()).unwrap_or_default();
                    return Err(Error::Diagnostic {code:"E_CONFLICT",message:"배선의 도체 간격과 금지 영역을 확인하세요.",
                        details:json!({"field_path":"points","object_id":obstacle.source["id"],"distance_mm":gap,
                            "message_ko":format!("배선 {index}구간과 {name}의 실제 간격 {} mm를 확인하세요.",format_mm(gap))})});
                }
            }
        }
    }
    Ok(())
}

/// @brief 구리면 재채움 간격이 현 배선보다 작으면 파생 섬의 실제 경계를 다시 확인한다.
pub(in crate::project) fn check_refill(before: &Value, after: &Value, items: &[(usize,Value)], net: &Value,
    clearance: f64, budget: &mut usize) -> Result<()>
{
    for (owner,record) in copper::active(before)
    {
        if record["values"]["clearance_mm"].as_f64().is_none_or(|stored| stored >= clearance)
        {
            continue;
        }
        let original = rows(&before["geometry"]).iter().find(|row| row["id"] == owner)
            .ok_or(Error::Integrity("구리면의 원래 기준 도체가 없습니다."))?;
        if original["net_id"] == *net
        {
            continue;
        }
        let filling = rows(&after["geometry"]).iter().filter(|row|
            copper::owner_of(after,row["id"].as_str().unwrap_or_default()) == owner).collect::<Vec<_>>();
        for (_,item) in items.iter().filter(|(_,row)| geometry_on_layer(after,row,&original["layer_id"]))
        {
            let shape = Footprint::read_geometry(after,item,None)?;
            for fill in &filling
            {
                let area = Footprint::read_geometry(after,fill,None)?;
                if shape.separation(&area,budget)?.distance+shape.guard < clearance
                {
                    return Err(Error::Conflict("구리면 채움 간격을 현재 배선의 요구 간격까지 늘리세요.").at_field("clearance_mm"));
                }
            }
        }
    }
    Ok(())
}

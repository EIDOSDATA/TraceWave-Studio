//! @brief 그리기 관계와 일치 끝점의 연동 편집을 한 개정에 보존한다.

use super::{DESIGN,DRAW,Prepared,canvas_public,copper,design_edit,edit_patch,endpoint,exact,find,pcb_features,rows,sketch,uuid};
use crate::{Error,Result};
use serde_json::{Value,json};
use std::collections::{BTreeMap,BTreeSet};
use uuid::Uuid;

const KEY: &str = "rfad.sketch-constraints";
const RELATIONS: &str = "values.relations";

fn anchor(geometry: &Value, point: &str) -> Value
{
    json!({"id":geometry,"point":point})
}

/// @brief 현재 좌표를 그대로 만족하는 명시 그리기 관계의 구속 그룹을 구성한다.
fn proposed_group(document: &Value, geometry: &Value, requested: &Value) -> Result<Value>
{
    let requested = requested.as_array().filter(|rows| (1..=3).contains(&rows.len()))
        .ok_or(Error::Schema("한 번에 그리기 관계를 1~3개 선택하세요.").at_field(RELATIONS))?;
    let id = &geometry["id"];
    let origin = anchor(id,"start");
    let mut constraints = Vec::new();
    let mut keys = BTreeSet::new();
    for spec in requested
    {
        let kind = spec["kind"].as_str().unwrap_or_default();
        let (key,relation) = match kind
        {
            "parallel" if geometry["kind"] == "line_path" && exact(spec,&["kind","axis"]) =>
            {
                if !matches!(spec["axis"].as_str(),Some("x" | "y"))
                {
                    return Err(Error::Schema("수평 또는 수직 기준축을 선택하세요.").at_field(RELATIONS));
                }
                ("axis",json!({"kind":kind,"axis":spec["axis"],"refs":[origin]}))
            }
            "coincident" | "midpoint" | "tangent" if exact(spec,&["kind","endpoint","target"]) =>
            {
                let endpoint = spec["endpoint"].as_str().unwrap_or_default();
                let target = &spec["target"];
                if !exact(target,&["id","point"]) || !matches!(target["point"].as_str(),Some("start" | "end" | "center"))
                {
                    return Err(Error::Schema("선택한 스케치 기준점 종류가 올바르지 않습니다.").at_field(RELATIONS));
                }
                uuid(&target["id"],RELATIONS)?;
                let candidate = find(document,&target["id"]).filter(|row| row["layer_id"] == geometry["layer_id"]
                    && row["frame_id"] == geometry["frame_id"] && matches!(row["kind"].as_str(),Some("line_path" | "arc_path")))
                    .ok_or(Error::Conflict("같은 층에서 그리기 관계를 연결할 끝점이나 중점을 선택하세요.").at_field(RELATIONS))?;
                if !matches!(endpoint,"start" | "end") || !matches!(target["point"].as_str(),Some("start" | "end"))
                    || kind == "midpoint" && (candidate["kind"] != "line_path" || target["point"] != "start")
                    || kind == "tangent" && (geometry["kind"] != "line_path" || candidate["kind"] != "arc_path" || endpoint != "start")
                {
                    return Err(Error::Conflict("같은 층에서 그리기 관계를 연결할 끝점이나 중점을 선택하세요.").at_field(RELATIONS));
                }
                let mut refs = vec![anchor(id,endpoint),target.clone()];
                if kind == "midpoint"
                {
                    refs.push(anchor(&target["id"],"end"));
                }
                let key = if kind == "tangent"
                {
                    "tangent"
                }
                else
                {
                    endpoint
                };
                (key,json!({"kind":kind,"refs":refs}))
            }
            _ => return Err(Error::Schema("지원하는 그리기 관계를 선택하세요.").at_field(RELATIONS)),
        };
        if !keys.insert(key)
        {
            return Err(Error::Conflict("같은 기준에 관계를 중복 지정했습니다.").at_field(RELATIONS));
        }
        constraints.push(relation);
    }
    for row in constraints.iter().filter(|row| row["kind"] == "tangent")
    {
        if !constraints.iter().any(|item| item["kind"] == "coincident" && item["refs"] == row["refs"])
        {
            return Err(Error::Conflict("접선과 함께 같은 원호 끝점의 일치 관계가 필요합니다.").at_field(RELATIONS));
        }
    }
    let group = Uuid::new_v5(&uuid(id,"values.id")?,b"rfad.sketch.drawing");
    let name = geometry["name"].as_str().unwrap_or_default();
    Ok(json!({"id":group,"expected":null,"replacement":{"id":group,"name":format!("{name} 그리기 관계"),
        "selection_ids":[id],"datum":origin,"axis":"x","constraints":constraints,"protected":[]}}))
}

fn command(geometry: &Value, sketch: &Value) -> Value
{
    json!({"type":DRAW,"payload":{"geometry":geometry,"sketch":sketch}})
}

/// @brief 도체와 저장된 관계를 함께 바꾸며 삭제 시에도 두 사본의 역명령을 유지한다.
pub(super) fn drawing_change(before: &Value, payload: &Value) -> Result<(Value,Value,Vec<Uuid>)>
{
    if !exact(payload,&["geometry","sketch"])
    {
        return Err(Error::Schema("그리기 이력의 필드가 다릅니다."));
    }
    let geometry = &payload["geometry"];
    let sketch_change = &payload["sketch"];
    let (document,geometry_inverse,mut changed) = design_edit::change_drawing_geometry(before,geometry)?;
    let document = sketch::replay(&document,sketch_change)?;
    let group = uuid(&sketch_change["id"],"sketch.id")?;
    if changed.contains(&group)
    {
        return Err(Error::Integrity("그리기 관계 ID가 도체와 겹칩니다."));
    }
    changed.push(group);
    let inverse = json!({"id":group,"expected":sketch_change["replacement"],"replacement":sketch_change["expected"]});
    Ok((document,command(&geometry_inverse,&inverse),changed))
}

pub(super) fn drawing(before: &Value, geometry: &Value, relationships: &Value) -> Result<Prepared>
{
    let geometry_command = json!({"type":"geometry.set","payload":{"geometry":geometry}});
    let forward = command(&geometry_command,&proposed_group(before,geometry,relationships)?);
    let (mut after,inverse,mut changed) = drawing_change(before,&forward["payload"])?;
    let fill = copper::propagate(before,&mut after,copper::Trigger::Geometry(&changed))?;
    pcb_features::validate_document(&after)?;
    for id in fill.changed
    {
        if !changed.contains(&id)
        {
            changed.push(id);
        }
    }
    let forward = copper::command(forward,fill.forward);
    let inverse = copper::command(inverse,fill.inverse);
    let invalidation = DESIGN.iter().copied().chain(["sketch_constraints"]).map(str::to_owned).collect();
    Ok(Prepared {document:after,forward,inverse,changed,invalidation})
}

type Anchor<'a> = (&'a str,&'a str);

fn coincident_items<'a>(document: &'a Value, selected: Anchor<'a>) -> Vec<Anchor<'a>>
{
    let mut graph: BTreeMap<Anchor<'a>,BTreeSet<Anchor<'a>>> = BTreeMap::new();
    for group in rows(&document["extensions"][KEY]["groups"])
    {
        for relation in rows(&group["constraints"]).iter().chain(rows(&group["protected"])).filter(|row| row["kind"] == "coincident")
        {
            let [left,right] = rows(&relation["refs"])
            else
            {
                continue;
            };
            let decode = |value: &'a Value| Some((value["id"].as_str()?,value["point"].as_str()?));
            if let (Some(left),Some(right)) = (decode(left),decode(right))
            {
                graph.entry(left).or_default().insert(right);
                graph.entry(right).or_default().insert(left);
            }
        }
    }
    let mut reached = BTreeSet::new();
    let mut pending = vec![selected];
    while let Some(next) = pending.pop()
    {
        if reached.insert(next) && let Some(previous) = graph.get(&next)
        {
            pending.extend(previous);
        }
    }
    reached.remove(&selected);
    std::iter::once(selected).chain(reached).collect()
}

/// @brief 원호가 있으면 실제 반경에 투영한 공통 끝점을 써서 연결을 유지한다.
pub(super) fn coincident(document: &Value, row: &Value, end: &Value, point: &Value) -> Result<Option<Prepared>>
{
    let Some(end) = end.as_str().filter(|&end| matches!(end,"start" | "end"))
    else
    {
        return Ok(None);
    };
    let id = row["id"].as_str().ok_or(Error::Integrity("그리기 원본의 도체 ID가 없습니다."))?;
    let selected = (id,end);
    let anchors = coincident_items(document,selected);
    if anchors.len() == 1
    {
        return Ok(None);
    }
    let members = anchors.iter().map(|(id,_)| *id).collect::<BTreeSet<_>>();
    if members.len() != anchors.len() || anchors.iter().any(|(_,end)| !matches!(*end,"start" | "end"))
    {
        return Err(Error::Conflict("한 객체의 두 끝점이나 고정 중심을 함께 이동할 수 없습니다.").at_field("values.endpoint"));
    }
    if let Some(reason) = canvas_public::translation_block(document,&members,false)
    {
        return Err(Error::Conflict(reason).at_field("values.id"));
    }
    let (leader,name) = anchors.iter().copied().find(|(id,_)| find(document,&json!(id)).is_some_and(|row| row["kind"] == "arc_path"))
        .unwrap_or(selected);
    let lead = find(document,&json!(leader)).ok_or(Error::Integrity("끝점 연동의 원래 도체가 없습니다."))?;
    let changed = endpoint::moved(document,lead,&json!(name),point)?;
    let position = json!(endpoint::located(document,&changed,name)?);
    let mut moved = BTreeMap::from([(leader,changed)]);
    for (id,end) in anchors.into_iter().filter(|(id,_)| *id != leader)
    {
        let row = find(document,&json!(id)).ok_or(Error::Integrity("끝점 연동의 원래 도체가 없습니다."))?;
        moved.insert(id,endpoint::moved(document,row,&json!(end),&position)?);
    }
    let mut after = document.clone();
    for row in after["geometry"].as_array_mut().into_iter().flatten()
    {
        if let Some(replacement) = row["id"].as_str().and_then(|id| moved.get(id))
        {
            *row = replacement.clone();
        }
    }
    Ok(Some(edit_patch(document,after,"sketch.move_endpoint","일치하는 스케치 끝점 연동 이동")?))
}

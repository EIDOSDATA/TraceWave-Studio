//! @brief 공개 배선 조회와 적용에서 같은 다구간 PCB 명령을 구성한다.

use super::{Edit,EditTarget,NativeCommand,PendingEdit,Project,canvas_scene,design_edit::copper,parameter_edit,pcb_features,pcb_import::patch};
use crate::project::design_validation::route as clearance;
use crate::{Error,MoveReceipt,Result};
use serde_json::{Value,json};
use std::collections::{BTreeMap,BTreeSet};
use uuid::Uuid;

pub(crate) const REVIEW: &str = "canvas.route.review";
pub(super) const PATCH: &str = "pcb.features.replace";
const OPERATION: &str = "trace.route";
const REASON: &str = "선택한 넷의 대화식 다구간 배선";
const FLAGS: &[&str] = &["revision","geometry","physics","network","metrics","assessment","exports","design_checks"];

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn uuid(value: &Value, field: &'static str) -> Result<Uuid>
{
    value.as_str().and_then(|text| Uuid::parse_str(text).ok().filter(|id| id.to_string() == text))
        .ok_or(Error::Schema("정규 UUID 문자열이 필요합니다.").at_field(field))
}

fn number(value: &Value, field: &'static str) -> Result<f64>
{
    value.as_f64().filter(|value| value.is_finite()).ok_or(Error::Schema("유한한 숫자를 입력하세요.").at_field(field))
}

fn coordinate(value: &Value, field: &'static str) -> Result<f64>
{
    let value = number(value,field)?;
    if value.abs() > 1e6
    {
        return Err(Error::Resource("2D 편집의 좌표 또는 치수 범위를 벗어났습니다.").at_field(field));
    }
    Ok(value)
}

fn quantity(value: f64, angular: bool) -> Value
{
    let (unit,dimension,si) = match angular
    {
        true => ("deg","angle",value.to_radians()),
        false => ("mm","length",value*0.001),
    };
    json!({"value_si":si+0.0,"dimension":dimension,"display_unit":unit,"status":"user_entered","source_refs":[]})
}

fn position(value: &Value) -> Result<[f64;2]>
{
    let [x,y] = rows(value)
    else
    {
        return Err(Error::Schema("배선 경유점에 X·Y 좌표를 입력하세요.").at_field("points"));
    };
    Ok([coordinate(x,"points")?,coordinate(y,"points")?])
}

fn occupied(document: &Value, id: &str) -> bool
{
    parameter_edit::occupied(document,id) || document["parameters"].get(id).is_some()
}

fn fields(value: &Value, expected: &[&str]) -> bool
{
    value.as_object().is_some_and(|actual| expected.len() == actual.len() && expected.iter().all(|key| actual.contains_key(*key)))
}

struct Transition
{
    layer: Uuid,
    pad: f64,
    hole: f64,
    plating: f64,
    tool: f64,
}

fn transitions(values: &Value, points: usize, layers: &BTreeMap<Uuid,u64>, mut layer: Uuid) -> Result<BTreeMap<usize,Transition>>
{
    let Some(values) = values.get("transitions")
    else
    {
        return Ok(BTreeMap::new());
    };
    let changes = values.as_array().filter(|items| items.len() <= 8)
        .ok_or(Error::Resource("한 배선에는 층 전환을 최대 8개 지정할 수 있습니다.").at_field("transitions"))?;
    let mut previous = 0;
    let mut result = BTreeMap::new();
    for row in changes
    {
        if !fields(row,&["index","layer_id","pad_diameter_mm","finished_hole_diameter_mm","plating_thickness_mm","tool_hole_diameter_mm"])
        {
            return Err(Error::Schema("비아의 경유점, 층과 네 치수를 입력하세요.").at_field("transitions"));
        }
        let index = row["index"].as_i64().ok_or(Error::Schema("비아의 경유점, 층과 네 치수를 입력하세요.").at_field("transitions"))?;
        let next = uuid(&row["layer_id"],"transitions")?;
        if index <= previous || index >= points as i64 || next == layer || !layers.contains_key(&next)
        {
            return Err(Error::Conflict("오름차순 경유점에서 다른 도체층을 선택하세요.").at_field("transitions"));
        }
        let pad = coordinate(&row["pad_diameter_mm"],"pad_diameter_mm")?;
        let hole = coordinate(&row["finished_hole_diameter_mm"],"finished_hole_diameter_mm")?;
        let plating = coordinate(&row["plating_thickness_mm"],"plating_thickness_mm")?;
        let tool = coordinate(&row["tool_hole_diameter_mm"],"tool_hole_diameter_mm")?;
        if hole <= 0.0 || tool < hole || tool >= pad || plating <= 0.0 || hole+2.0*plating >= pad
        {
            return Err(Error::Geometry("랜드가 공구 및 도금 외경보다 커야 하며 완성 홀과 도금은 양수여야 합니다.").at_field("transitions"));
        }
        result.insert(index as usize,Transition {layer:next,pad,hole,plating,tool});
        previous = index;
        layer = next;
    }
    Ok(result)
}

fn via_parts(route: Uuid, base: &Value, current: Uuid, change: &Transition, index: usize, center: &Value, orders: &BTreeMap<Uuid,u64>)
    -> [Value;3]
{
    let mut layers = [current,change.layer];
    layers.sort_by_key(|id| orders[id]);
    let prefix = format!("transition:{index}");
    let diameter = quantity(change.pad,false);
    let pads = layers.map(|layer| {
        let mut pad = base.clone();
        pad["id"] = json!(Uuid::new_v5(&route,format!("{prefix}:pad:{layer}").as_bytes()));
        pad["kind"] = json!("pad");
        pad["pad_shape"] = json!("circle");
        pad["layer_id"] = json!(layer);
        pad["center"] = center.clone();
        pad["size"] = json!([diameter,diameter]);
        pad["rotation"] = quantity(0.0,true);
        pad
    });
    let mut via = base.clone();
    via["kind"] = json!("via");
    via["id"] = json!(Uuid::new_v5(&route,format!("{prefix}:via").as_bytes()));
    via["layer_id"] = json!(layers[0]);
    via["end_layer_id"] = json!(layers[1]);
    via["fill"] = json!("none");
    via["center"] = center.clone();
    via["pad_ids"] = json!([pads[0]["id"],pads[1]["id"]]);
    for (key,value) in [("finished_hole_diameter",change.hole),("plating_thickness",change.plating),("tool_hole_diameter",change.tool)]
    {
        via[key] = quantity(value,false);
    }
    let [first,second] = pads;
    [first,second,via]
}

struct Route
{
    document: Value,
    forward: Value,
    inverse: Value,
    changed: Vec<Uuid>,
}

/// @brief 지정한 경로를 선·랜드·비아와 원래 구리면의 정확한 변경 이력으로 만든다.
fn prepare(document: &Value, values: &Value) -> Result<Route>
{
    let mut keys = vec!["id","source_id","layer_id","points","width_mm","clearance_mm"];
    if values.get("transitions").is_some()
    {
        keys.push("transitions");
    }
    if !fields(values,&keys)
    {
        return Err(Error::Schema("작업에 필요한 필드와 허용한 필드를 확인하십시오.").at_field("values"));
    }
    let identity = uuid(&values["id"],"values.id")?;
    if occupied(document,&identity.to_string())
    {
        return Err(Error::Conflict("생성 ID가 기존 객체와 충돌합니다. 원본을 덮어쓰지 않았습니다.").at_field("values.id"));
    }
    let source = uuid(&values["source_id"],"source_id")?;
    let mut layer = uuid(&values["layer_id"],"layer_id")?;
    let orders = rows(&document["stackup"]).iter().filter(|row| row["role"] == "conductor").map(|row| {
        let id = uuid(&row["id"],"layer_id")?;
        let order = row["order"].as_u64().ok_or(Error::Integrity("도체층 원본의 순서가 없습니다."))?;
        Ok((id,order))
    }).collect::<Result<BTreeMap<_,_>>>()?;
    let seed = rows(&document["geometry"]).iter().find(|row| row["id"] == source.to_string())
        .filter(|row| !row["net_id"].is_null() && orders.contains_key(&layer) && copper::on_layer(document,row,&json!(layer)))
        .ok_or(Error::Conflict("배선 시작점으로 현재 층에 넷이 지정된 도체를 선택하세요.").at_field("source_id"))?;
    let raw = values["points"].as_array().filter(|points| (2..=33).contains(&points.len()))
        .ok_or(Error::Resource("배선에는 시작점을 포함한 경유점 2~33개가 필요합니다.").at_field("points"))?;
    let points = raw.iter().map(position).collect::<Result<Vec<_>>>()?;
    let changes = transitions(values,points.len(),&orders,layer)?;
    let width = coordinate(&values["width_mm"],"width_mm")?;
    let gap = number(&values["clearance_mm"],"clearance_mm")?;
    if width <= 0.0 || !(0.0..=1e6).contains(&gap)
    {
        return Err(Error::Schema("선폭은 양수이고 간격은 0~1000000 mm여야 합니다.").at_field("clearance_mm"));
    }
    if seed["frame_id"] != document["board"]["frame_id"] || document["board"].is_null()
    {
        return Err(Error::Conflict("기판 좌표계의 시작 도체를 선택하세요.").at_field("source_id"));
    }
    clearance::validate_seed(document,seed,points[0])?;
    let path = points.iter().map(|point| json!(point.map(|value| quantity(value,false)))).collect::<Vec<_>>();
    let base = json!({"frame_id":seed["frame_id"],"net_id":seed["net_id"],"material_ref":seed["material_ref"],
        "include_in_em":seed["include_in_em"],"include_in_export":seed["include_in_export"],"role":"conductor","source_ref":null});
    let mut generated = Vec::new();
    let mut names = rows(&document["geometry"]).iter().filter_map(|row| row["name"].as_str().map(str::to_owned)).collect::<Vec<_>>();
    let mut unique = BTreeSet::new();
    for (offset,pair) in path.windows(2).enumerate()
    {
        let index = offset+1;
        let id = if offset == 0
        {
            identity
        }
        else
        {
            Uuid::new_v5(&identity,format!("route:{offset}").as_bytes())
        };
        let mut line = base.clone();
        line["kind"] = json!("line_path");
        line["id"] = json!(id);
        line["layer_id"] = json!(layer);
        line["start"] = pair[0].clone();
        line["end"] = pair[1].clone();
        line["width"] = quantity(width,false);
        let mut parts = vec![line];
        if let Some(change) = changes.get(&index)
        {
            parts.extend(via_parts(identity,&base,layer,change,index,&pair[1],&orders));
            layer = change.layer;
        }
        for mut row in parts
        {
            let id = row["id"].as_str().unwrap_or_default();
            if !unique.insert(id.to_owned()) || occupied(document,id)
            {
                return Err(Error::Conflict("배선 구간 또는 층 전환 ID가 기존 도체와 겹칩니다.").at_field("id"));
            }
            let name = canvas_scene::numbered_name(canvas_scene::shape_name_prefix(&row),names.iter().map(String::as_str));
            row["name"] = json!(name);
            names.push(name);
            generated.push((index,row));
        }
    }
    let mut budget = clearance::BUDGET;
    clearance::validate(document,seed,&generated,gap,&mut budget)?;
    let mut after = document.clone();
    after["schema_version"] = json!("rfad.project/0.6");
    let geometry = after["geometry"].as_array_mut().ok_or(Error::Integrity("배선의 형상 목록이 없습니다."))?;
    geometry.extend(generated.iter().map(|(_,row)| row.clone()));
    geometry.sort_by(|left,right| left["id"].as_str().cmp(&right["id"].as_str()));
    let forward = patch::build(document,&after,OPERATION,REASON)?;
    let inverse = patch::build(&after,document,"history.restore",REASON)?;
    let trigger = copper::Trigger::Geometry(&forward.changed_ids);
    let fill = copper::propagate(document,&mut after,trigger)?;
    if !fill.changed.is_empty()
    {
        clearance::check_refill(document,&after,&generated,&seed["net_id"],gap,&mut budget)?;
    }
    pcb_features::validate_document(&after)?;
    let mut changed = patch_ids(&forward.payload)?;
    for id in fill.changed
    {
        if !changed.contains(&id)
        {
            changed.push(id);
        }
    }
    let forward = copper::command(json!({"type":PATCH,"payload":forward.payload}),fill.forward);
    let inverse = copper::command(json!({"type":PATCH,"payload":inverse.payload}),fill.inverse);
    Ok(Route {document:after,forward,inverse,changed})
}

fn review_message(error: &Error) -> String
{
    if let Error::Diagnostic {details,..} = error && let Some(text) = details["message_ko"].as_str()
    {
        return text.to_owned();
    }
    let message = error.to_string();
    message.split_once(' ').map_or(message.as_str(),|(_,text)| text).to_owned()
}

pub(super) fn patch_ids(payload: &Value) -> Result<Vec<Uuid>>
{
    let mut result = Vec::new();
    for row in rows(&payload["changes"])
    {
        let id = uuid(&row["id"],"id")?;
        if !result.contains(&id)
        {
            result.push(id);
        }
    }
    Ok(result)
}

pub(super) fn replay(before: &Value, payload: &Value, fill: Option<&Value>) -> Result<Value>
{
    let mut after = patch::apply(before,payload)?;
    if let Some(fill) = fill
    {
        copper::replay(before,&mut after,fill)?;
    }
    pcb_features::validate_document(&after)?;
    Ok(after)
}

impl Project
{
    pub(crate) fn public_route_review(&self, data: &Value) -> Result<Value>
    {
        if !fields(data,&["expected_revision","values"])
        {
            return Err(Error::Schema("배선 검토의 원래 필드가 다릅니다."));
        }
        let expected = uuid(&data["expected_revision"],"expected_revision")?;
        if expected != self.head()
        {
            return Err(Error::Conflict("배선 검토 중 기준 개정이 변경되었습니다.").at_field("expected_revision"));
        }
        let before = self.read_revision(expected)?;
        let checked = prepare(&before,&data["values"]);
        let message = match &checked
        {
            Ok(_) => "배선의 도체 간격과 금지 영역을 확인했습니다.".to_owned(),
            Err(error) => review_message(error),
        };
        Ok(json!({"valid":checked.is_ok(),"revision_id":expected,"message":message}))
    }

    pub(super) fn commit_route(&mut self, mut pending: PendingEdit, expected: Uuid, values: &Value) -> Result<MoveReceipt>
    {
        if let Some(replay) = self.replay_or_check(pending.request_key,pending.command_id,expected,&pending.request_hash)?
        {
            return Ok(replay);
        }
        let before = self.read_revision(expected)?;
        let route = prepare(&before,values)?;
        let flags = FLAGS.iter().map(|scope| (*scope).to_owned()).collect::<Vec<_>>();
        let schema_migration = (before["schema_version"] != route.document["schema_version"]).then(||
            json!({"from":before["schema_version"],"to":route.document["schema_version"],"original_revision":expected}));
        let mut history = self.edit_history().clone();
        history.record(Edit {before:expected,after:pending.revision_id,command_id:Some(pending.command_id),target:EditTarget::Archive {
            changed_ids:route.changed.clone(),undo_changed_ids:None,undo_invalidation:flags.clone(),redo_invalidation:flags.clone()
        }});
        pending.changed_ids = route.changed;
        pending.invalidation_set = Some(flags);
        pending.native_command = Some(NativeCommand::Design {forward:route.forward,inverse:route.inverse,schema_migration,design_rules_editor:None});
        self.commit_edit(route.document,pending,history)
    }
}

//! @brief 2D 그리기, 지우기와 끝점 이동을 같은 Rust 설계 명령으로 실행한다.

mod endpoint;
mod links;

use super::{DesignKind,Edit,EditTarget,MoveRequest,NativeCommand,PendingEdit,Project,canvas_public,canvas_scene,
    design_edit::{self,Entity,copper},parameter_edit,pcb_features,pcb_import::patch,route,sketch};
use crate::{Error,MoveReceipt,Result,canonical_hash};
use serde_json::{Value,json};
use time::OffsetDateTime;
use uuid::Uuid;

pub(crate) const OPERATIONS: &[&str] = &["create_board","create_circular_board","create_layer","create_dielectric_layer",
    "create_line","create_route","create_arc","create_polygon","create_pad","create_via","translate","move_endpoint","remove"];
pub(in crate::project) const DRAW: &str = "sketch.drawing.apply";
const DESIGN: &[&str] = &["revision","geometry","physics","network","metrics","assessment","exports"];

pub(crate) fn capabilities() -> Value
{
    json!({"profile":super::CANVAS_PROFILE,"source":"draft_revision","unit":"mm","angle_unit":"deg","operations":OPERATIONS,
        "full_document_returned":false,"max_dto_bytes":canvas_scene::MAX_CANVAS_BYTES})
}

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn uuid(value: &Value, key: &'static str) -> Result<Uuid>
{
    value.as_str().and_then(|text| Uuid::parse_str(text).ok().filter(|id| id.to_string() == text))
        .ok_or(Error::Schema("정규 UUID 식별자가 필요합니다.").at_field(key))
}

fn exact(value: &Value, keys: &[&str]) -> bool
{
    value.as_object().is_some_and(|fields| fields.len() == keys.len() && keys.iter().all(|key| fields.contains_key(*key)))
}

fn find<'a>(document: &'a Value, id: &Value) -> Option<&'a Value>
{
    rows(&document["geometry"]).iter().find(|shape| shape["id"] == *id)
}

fn quantity(value: &Value, unit: &str, path: &str, missing: bool) -> Result<Value>
{
    let dimension = if unit == "deg"
    {
        "angle"
    }
    else
    {
        "length"
    };
    let scale = crate::project::network_import::quantity::unit_scale(unit,dimension)
        .ok_or_else(|| Error::at_path("E_UNIT","화면 입력 단위를 확인하세요.",path))?;
    if missing && value.is_null()
    {
        return Ok(json!({"value_si":null,"dimension":dimension,"display_unit":unit,"status":"missing","source_refs":[]}));
    }
    let entered = value.as_f64().filter(|value| value.is_finite())
        .ok_or_else(|| Error::at_path("E_UNIT","단위가 명시된 유한 숫자가 필요합니다.",path))?;
    let si = entered*scale;
    if !si.is_finite() || entered != 0.0 && si == 0.0
    {
        return Err(Error::at_path("E_UNIT","수량을 유한한 SI 값으로 표현할 수 없습니다.",path));
    }
    Ok(json!({"value_si":si+0.0,"dimension":dimension,"display_unit":unit,"status":"user_entered","source_refs":[]}))
}

fn point(value: &Value, path: &str) -> Result<Value>
{
    let [x,y] = rows(value)
    else
    {
        return Err(Error::at_path("E_SCHEMA","평면 좌표 두 값을 입력하십시오.",path));
    };
    Ok(json!([quantity(x,"mm",&format!("{path}.0"),false)?,quantity(y,"mm",&format!("{path}.1"),false)?]))
}

fn loop_points(value: &Value, path: &str) -> Result<Value>
{
    let points = value.as_array().ok_or_else(|| Error::at_path("E_SCHEMA","외곽과 구멍은 점 목록으로 입력하십시오.",path))?;
    Ok(json!(points.iter().enumerate().map(|(index,value)| point(value,&format!("{path}.{index}"))).collect::<Result<Vec<_>>>()?))
}

fn validate_values(operation: &str, values: &Value) -> Result<Uuid>
{
    let mut fields = match operation
    {
        "create_board" => vec!["id","width_mm","height_mm"],
        "create_circular_board" => vec!["id","center_x_mm","center_y_mm","radius_mm"],
        "create_layer" | "create_dielectric_layer" => vec!["id","name"],
        "create_line" => vec!["id","layer_id","width_mm","start","end"],
        "create_arc" => vec!["id","layer_id","width_mm","center","radius_mm","start_angle_deg","sweep_angle_deg"],
        "create_polygon" => vec!["id","layer_id","outer","holes"],
        "create_pad" => vec!["id","layer_id","pad_shape","center","width_mm","height_mm","rotation_deg"],
        "create_via" => vec!["id","layer_id","end_layer_id","center","finished_hole_diameter_mm","plating_thickness_mm","tool_hole_diameter_mm","pad_ids"],
        "move_endpoint" => vec!["id","endpoint","point"],
        "remove" => vec!["id"],
        _ => return Err(Error::Unsupported("지원하지 않는 2D 편집 작업입니다.").at_field("operation")),
    };
    if matches!(operation,"create_line" | "create_arc") && values.get("relations").is_some()
    {
        fields.push("relations");
    }
    if !exact(values,&fields)
    {
        return Err(Error::Schema("작업에 필요한 필드와 허용한 필드를 확인하십시오.").at_field("values"));
    }
    uuid(&values["id"],"values.id")
}

fn board(document: &Value, operation: &str, id: Uuid, values: &Value) -> Result<Value>
{
    if !document["board"].is_null()
    {
        return Err(Error::Conflict("기판이 이미 있습니다. 속성 편집으로 기존 기판을 수정하십시오.").at_field("board"));
    }
    let length = |key: &str| quantity(&values[key],"mm",&format!("values.{key}"),false);
    let outline = if operation == "create_circular_board"
    {
        json!({"kind":"circle","center":[length("center_x_mm")?,length("center_y_mm")?],"radius":length("radius_mm")?})
    }
    else
    {
        json!({"kind":"rectangle","width":length("width_mm")?,"height":length("height_mm")?})
    };
    Ok(json!({"board":{"id":id,"frame_id":document["frames"]["board"]["id"],"outline":outline,
        "thickness_convention":"finished","name":"기판 01"}}))
}

fn layer(document: &Value, operation: &str, id: Uuid, values: &Value) -> Result<Value>
{
    let (role,unit) = if operation == "create_dielectric_layer"
    {
        ("dielectric","mm")
    }
    else
    {
        ("conductor","um")
    };
    let order = rows(&document["stackup"]).iter().filter_map(|row| row["order"].as_i64()).max().unwrap_or(-1)
        .checked_add(1).ok_or(Error::Resource("도체층 순서 상한을 초과했습니다."))?;
    Ok(json!({"layer":{"id":id,"name":values["name"],"role":role,"order":order,
        "z_min":quantity(&Value::Null,"mm","z_min",true)?,"thickness":quantity(&Value::Null,unit,"thickness",true)?,"material_id":null}}))
}

fn shape(document: &Value, operation: &str, id: Uuid, values: &Value) -> Result<Value>
{
    if document["board"].is_null()
    {
        return Err(Error::Geometry("패턴을 만들기 전에 기판을 생성하십시오.").at_field("board"));
    }
    let (kind,role) = match operation
    {
        "create_line" => ("line_path","conductor"),
        "create_arc" => ("arc_path","conductor"),
        "create_polygon" => ("planar_region","ground"),
        "create_pad" => ("pad","conductor"),
        "create_via" => ("via","conductor"),
        _ => return Err(Error::Unsupported("지원하지 않는 2D 형상입니다.").at_field("operation")),
    };
    let mut geometry = json!({"id":id,"kind":kind,"role":role,"frame_id":document["board"]["frame_id"],
        "layer_id":uuid(&values["layer_id"],"values.layer_id")?,"net_id":null,"material_ref":null,"source_ref":null,
        "include_in_em":true,"include_in_export":true});
    let coordinates = |key: &str| point(&values[key],&format!("values.{key}"));
    let length = |key: &str| quantity(&values[key],"mm",&format!("values.{key}"),false);
    let angle = |key: &str| quantity(&values[key],"deg",&format!("values.{key}"),false);
    match kind
    {
        "line_path" =>
        {
            geometry["start"] = coordinates("start")?;
            geometry["end"] = coordinates("end")?;
            geometry["width"] = length("width_mm")?;
        }
        "arc_path" =>
        {
            geometry["center"] = coordinates("center")?;
            geometry["radius"] = length("radius_mm")?;
            geometry["width"] = length("width_mm")?;
            geometry["start_angle"] = angle("start_angle_deg")?;
            geometry["sweep_angle"] = angle("sweep_angle_deg")?;
        }
        "planar_region" =>
        {
            geometry["outer"] = loop_points(&values["outer"],"values.outer")?;
            let holes = values["holes"].as_array().ok_or(Error::Schema("외곽과 구멍은 점 목록으로 입력하십시오.").at_field("values.outer"))?;
            geometry["holes"] = json!(holes.iter().enumerate().map(|(index,row)| loop_points(row,&format!("values.holes.{index}")))
                .collect::<Result<Vec<_>>>()?);
        }
        "pad" =>
        {
            geometry["pad_shape"] = values["pad_shape"].clone();
            geometry["center"] = coordinates("center")?;
            geometry["size"] = json!([length("width_mm")?,length("height_mm")?]);
            geometry["rotation"] = angle("rotation_deg")?;
        }
        _ =>
        {
            geometry["center"] = coordinates("center")?;
            geometry["end_layer_id"] = json!(uuid(&values["end_layer_id"],"values.end_layer_id")?);
            geometry["fill"] = json!("none");
            geometry["pad_ids"] = values["pad_ids"].clone();
            for key in ["finished_hole_diameter","plating_thickness","tool_hole_diameter"]
            {
                let input = format!("{key}_mm");
                geometry[key] = quantity(&values[&input],"mm",&format!("values.{input}"),true)?;
            }
        }
    }
    let names = canvas_scene::labels(rows(&document["geometry"]))?;
    let label = canvas_scene::numbered_name(canvas_scene::shape_name_prefix(&geometry),names.values().map(String::as_str));
    geometry["name"] = json!(label);
    Ok(geometry)
}

pub(super) struct Prepared
{
    pub(super) document: Value,
    pub(super) forward: Value,
    pub(super) inverse: Value,
    pub(super) changed: Vec<Uuid>,
    pub(super) invalidation: Vec<String>,
}

fn edit_patch(document: &Value, mut after: Value, operation: &str, reason: &str) -> Result<Prepared>
{
    after["schema_version"] = json!("rfad.project/0.6");
    let forward = patch::build(document,&after,operation,reason)?;
    let inverse = patch::build(&after,document,"history.restore",reason)?;
    let fill = copper::propagate(document,&mut after,copper::Trigger::Geometry(&forward.changed_ids))?;
    pcb_features::validate_document(&after)?;
    let mut changed = route::patch_ids(&forward.payload)?;
    for id in fill.changed
    {
        if !changed.contains(&id)
        {
            changed.push(id);
        }
    }
    let forward = copper::command(json!({"type":route::PATCH,"payload":forward.payload}),fill.forward);
    let inverse = copper::command(json!({"type":route::PATCH,"payload":inverse.payload}),fill.inverse);
    let invalidation = DESIGN.iter().copied().chain(["design_checks"]).map(str::to_owned).collect();
    Ok(Prepared {document:after,forward,inverse,changed,invalidation})
}

/// @brief 저장된 스케치 연결 관계를 가진 도체는 평행 이동을 한 개정으로 기록한다.
pub(super) fn linked_translation(document: &Value, request: &MoveRequest) -> Result<Option<Prepared>>
{
    let key = request.geometry_id.to_string();
    let component = canvas_public::translation_members(document,&key);
    if component.len() <= 1
    {
        return Ok(None);
    }
    if let Some(reason) = canvas_public::translation_block(document,&component,true)
    {
        return Err(Error::Conflict(reason).at_field("values.id"));
    }
    let offsets = request.offsets_m()?;
    if offsets == [0.0,0.0]
    {
        return Err(Error::Conflict("이동량이 0입니다.").at_field("values"));
    }
    let mut after = document.clone();
    for row in after["geometry"].as_array_mut().into_iter().flatten()
    {
        if row["id"].as_str().is_some_and(|id| component.contains(id))
        {
            crate::project::precision::transform::visit_points_mut(row,|point| crate::translate::translate_point(point,offsets))?;
        }
    }
    Ok(Some(edit_patch(document,after,"sketch.translate","보존한 스케치 관계의 도체 연동 이동")?))
}

impl Project
{
    /// @brief 데스크톱 캔버스의 확정을 공개 요청과 같은 편집 및 이력 기록에 연결한다.
    pub fn apply_canvas_edit(&mut self, expected: Uuid, command: Uuid, operation: &str, values: &Value) -> Result<MoveReceipt>
    {
        let request_key = Uuid::new_v5(&command,b"desktop.canvas.apply");
        let request_hash = canonical_hash(&json!({"expected_revision":expected,"operation":operation,"values":values}))?;
        self.reject_other_response_key(request_key,&request_hash,OffsetDateTime::now_utc().unix_timestamp())?;
        let pending = PendingEdit {
            request_key,request_hash,command_id:command,revision_id:Uuid::new_v4(),changed_ids:Vec::new(),
            invalidation_set:None,history_action:None,native_command:None,public_expires_at:None,
        };
        self.commit_canvas(pending,expected,operation,values)
    }

    pub(super) fn commit_canvas(&mut self, pending: PendingEdit, expected: Uuid, operation: &str, values: &Value)
        -> Result<MoveReceipt>
    {
        if let Some(receipt) = self.replay_or_check(pending.request_key,pending.command_id,expected,&pending.request_hash)?
        {
            return Ok(receipt);
        }
        let id = validate_values(operation,values)?;
        let before = self.read_revision(expected)?;
        if operation.starts_with("create_") &&
            (parameter_edit::occupied(&before,&id.to_string()) || before["parameters"].get(id.to_string()).is_some())
        {
            return Err(Error::Conflict("생성 ID가 기존 객체와 충돌합니다. 원본을 덮어쓰지 않았습니다.").at_field("values.id"));
        }
        let (kind,payload) = match operation
        {
            "create_board" | "create_circular_board" => (DesignKind::Board,board(&before,operation,id,values)?),
            "create_layer" | "create_dielectric_layer" => (DesignKind::Set(Entity::Layer),layer(&before,operation,id,values)?),
            "remove" =>
            {
                find(&before,&json!(id)).ok_or(Error::Conflict("선택한 패턴이 없습니다.").at_field("values.id"))?;
                (DesignKind::Remove(Entity::Geometry),json!({"id":id}))
            }
            "move_endpoint" =>
            {
                let row = find(&before,&json!(id)).ok_or(Error::Conflict("선택한 패턴이 없습니다.").at_field("values.id"))?;
                if let Some(proposal) = links::coincident(&before,row,&values["endpoint"],&values["point"])?
                {
                    return self.store_canvas(pending,expected,&before,proposal);
                }
                let updated = endpoint::moved(&before,row,&values["endpoint"],&values["point"])?;
                (DesignKind::Set(Entity::Geometry),json!({"geometry":updated}))
            }
            _ =>
            {
                let row = shape(&before,operation,id,values)?;
                if let Some(relations) = values.get("relations")
                {
                    let proposal = links::drawing(&before,&row,relations)?;
                    return self.store_canvas(pending,expected,&before,proposal);
                }
                (DesignKind::Set(Entity::Geometry),json!({"geometry":row}))
            }
        };
        self.commit_design(pending,expected,kind,&payload,None)
    }

    pub(super) fn store_canvas(&mut self, mut pending: PendingEdit, expected: Uuid, before: &Value, proposal: Prepared) -> Result<MoveReceipt>
    {
        let mut history = self.edit_history().clone();
        history.record(Edit {before:expected,after:pending.revision_id,command_id:Some(pending.command_id),target:EditTarget::Archive {
            changed_ids:proposal.changed.clone(),undo_changed_ids:None,
            undo_invalidation:proposal.invalidation.clone(),redo_invalidation:proposal.invalidation.clone(),
        }});
        let schema_migration = (before["schema_version"] != proposal.document["schema_version"]).then(||
            json!({"from":before["schema_version"],"to":proposal.document["schema_version"],"original_revision":expected}));
        pending.changed_ids = proposal.changed;
        pending.invalidation_set = Some(proposal.invalidation);
        pending.native_command = Some(NativeCommand::Design {forward:proposal.forward,inverse:proposal.inverse,schema_migration,design_rules_editor:None});
        self.commit_edit(proposal.document,pending,history)
    }
}

pub(super) fn drawing_replay(before: &Value, payload: &Value, refill: Option<&Value>) -> Result<Value>
{
    let (mut document,_,_) = links::drawing_change(before,payload)?;
    if let Some(refill) = refill
    {
        copper::replay(before,&mut document,refill)?;
    }
    pcb_features::validate_document(&document)?;
    Ok(document)
}

pub(super) fn drawing_ids(payload: &Value) -> Result<Vec<Uuid>>
{
    let id = if payload["geometry"]["type"] == "geometry.set"
    {
        &payload["geometry"]["payload"]["geometry"]["id"]
    }
    else
    {
        &payload["geometry"]["payload"]["id"]
    };
    Ok(vec![uuid(id,"geometry.id")?,uuid(&payload["sketch"]["id"],"sketch.id")?])
}

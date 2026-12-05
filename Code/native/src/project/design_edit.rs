//! @brief 일반 설계 명령에서 원래 참조와 검증한 값을 한 개정에 저장한다.

pub(super) mod copper;
mod geometry;
mod geometry_dependencies;
pub(super) mod pattern;
mod port;
pub(super) mod rules;
mod stack;
pub(super) mod target;
pub(super) use stack::validate_intervals;
pub(super) use geometry::{references as validate_removed_geometry, validate as validate_pcb_member_geometry, validate_region as validate_geometry_region};
pub(super) use geometry_dependencies::check as check_precision_geometry_dependency;
pub(super) use pattern::propagate as propagate_connected_pattern;

use super::{Edit, EditTarget, NativeCommand, PendingEdit, Project, editable_archive_hash, external_key};
use super::{footprint_metadata, solver_conditions};
use super::parameter_edit::{checked_quantity, occupied};
use crate::{Error, MoveReceipt, Result};
use geo::{Area, Coord, LineString, Polygon, Validation};
use serde_json::{Value, json};
use uuid::Uuid;

const SCHEMA: &str = "rfad.project/0.6";
const INVALIDATION: &[&str] = &["revision", "geometry", "physics", "network", "metrics", "assessment", "exports"];

#[derive(Clone, Copy)]
pub(crate) enum DesignKind
{
    Board,
    Set(Entity),
    Remove(Entity),
    Rule { kind: rules::RuleKind, set: bool },
    TargetConstraints,
    TargetDefinition {set: bool},
    SolverCondition { insert: bool },
}

impl DesignKind
{
    pub(crate) const COMMANDS: &[&str] = &["board.set", "net.set", "net.remove", "material.set", "material.remove",
        "layer.set", "layer.remove", "port.set", "port.remove", "geometry.set", "geometry.remove",
        "connection.set", "connection.remove", "manufacturing_profile.set", "manufacturing_profile.remove", target::COMMAND,
        super::target_editor::SET,super::target_editor::REMOVE];

    pub(crate) fn parse(name: &str) -> Option<Self>
    {
        match name
        {
            "board.set" => Some(Self::Board),
            "net.set" => Some(Self::Set(Entity::Net)),
            "net.remove" => Some(Self::Remove(Entity::Net)),
            "material.set" => Some(Self::Set(Entity::Material)),
            "material.remove" => Some(Self::Remove(Entity::Material)),
            "layer.set" => Some(Self::Set(Entity::Layer)),
            "layer.remove" => Some(Self::Remove(Entity::Layer)),
            "port.set" => Some(Self::Set(Entity::Port)),
            "port.remove" => Some(Self::Remove(Entity::Port)),
            "geometry.set" => Some(Self::Set(Entity::Geometry)),
            "geometry.remove" => Some(Self::Remove(Entity::Geometry)),
            "connection.set" => Some(Self::Rule {kind: rules::RuleKind::Connection, set: true}),
            "connection.remove" => Some(Self::Rule {kind: rules::RuleKind::Connection, set: false}),
            "manufacturing_profile.set" => Some(Self::Rule {kind: rules::RuleKind::Manufacturing, set: true}),
            "manufacturing_profile.remove" => Some(Self::Rule {kind: rules::RuleKind::Manufacturing, set: false}),
            target::COMMAND => Some(Self::TargetConstraints),
            super::target_editor::SET => Some(Self::TargetDefinition {set:true}),
            super::target_editor::REMOVE => Some(Self::TargetDefinition {set:false}),
            _ => None,
        }
    }

    fn archived(name: &str) -> Option<Self>
    {
        match name
        {
            solver_conditions::INSERT => Some(Self::SolverCondition {insert:true}),
            solver_conditions::REMOVE => Some(Self::SolverCondition {insert:false}),
            _ => Self::parse(name),
        }
    }

    fn copper_trigger(self, ids: &[Uuid]) -> Option<copper::Trigger<'_>>
    {
        match self
        {
            Self::Board => Some(copper::Trigger::Board),
            Self::Set(Entity::Layer) | Self::Remove(Entity::Layer) => Some(copper::Trigger::Stack),
            Self::Set(Entity::Geometry) | Self::Remove(Entity::Geometry) => Some(copper::Trigger::Geometry(ids)),
            _ => None,
        }
    }

    fn command(self) -> String
    {
        match self
        {
            Self::Board => "board.set".to_owned(),
            Self::Set(kind) => format!("{}.set", kind.name()),
            Self::Remove(kind) => format!("{}.remove", kind.name()),
            Self::Rule {kind, set} => format!("{}.{}", kind.name(), if set { "set" } else { "remove" }),
            Self::TargetConstraints => target::COMMAND.to_owned(),
            Self::TargetDefinition {set:true} => super::target_editor::SET.to_owned(),
            Self::TargetDefinition {set:false} => super::target_editor::REMOVE.to_owned(),
            Self::SolverCondition {insert:true} => solver_conditions::INSERT.to_owned(),
            Self::SolverCondition {insert:false} => solver_conditions::REMOVE.to_owned(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Entity
{
    Net,
    Material,
    Layer,
    Port,
    Geometry,
}

impl Entity
{
    fn name(self) -> &'static str
    {
        match self
        {
            Self::Net => "net",
            Self::Material => "material",
            Self::Layer => "layer",
            Self::Port => "port",
            Self::Geometry => "geometry",
        }
    }

    fn collection(self) -> &'static str
    {
        match self
        {
            Self::Net => "nets",
            Self::Material => "materials",
            Self::Layer => "stackup",
            Self::Port => "ports",
            Self::Geometry => "geometry",
        }
    }
}

struct DesignEdit
{
    document: Value,
    changed_ids: Vec<Uuid>,
    inverse: Value,
}

impl Project
{
    /// @brief 기존 설계 참조가 유지되는 변경만 이력과 영수증에 함께 게시한다.
    pub(super) fn commit_design(&mut self, mut edit: PendingEdit, expected: Uuid, kind: DesignKind, payload: &Value,
        design_rules_editor: Option<Value>) -> Result<MoveReceipt>
    {
        if let Some(receipt) = self.replay_or_check(edit.request_key, edit.command_id, expected, &edit.request_hash)?
        {
            return Ok(receipt);
        }
        let before = self.read_revision(expected)?;
        let mut changed = design_edit(&before, kind, payload, None)?;
        let mut forward = json!({"type": kind.command(), "payload": payload});
        let pattern_ids = if matches!(kind, DesignKind::Set(Entity::Geometry) | DesignKind::Remove(Entity::Geometry))
        {
            pattern::propagate(&before, &mut changed.document)?
        }
        else
        {
            Vec::new()
        };
        let geometry_ids = [changed.changed_ids.as_slice(), &pattern_ids].concat();
        if let Some(trigger) = kind.copper_trigger(&geometry_ids)
        {
            let refill = copper::propagate(&before, &mut changed.document, trigger)?;
            check_count(&changed.document, "geometry")?;
            let metadata = footprint_metadata::update(&before, &mut changed.document, None)?;
            forward = copper::command(footprint_metadata::command(forward, footprint_metadata::inverse(&metadata)), refill.forward);
            changed.changed_ids.extend(footprint_metadata::changed_ids(&metadata)?);
            for id in pattern_ids.into_iter().chain(refill.changed)
            {
                if !changed.changed_ids.contains(&id)
                {
                    changed.changed_ids.push(id);
                }
            }
            changed.inverse = copper::command(footprint_metadata::command(changed.inverse, metadata), refill.inverse);
        }
        super::constraints::validate(&changed.document)?;
        let scopes = match kind
        {
            DesignKind::Rule {..} => rules::INVALIDATION,
            DesignKind::TargetConstraints => target::INVALIDATION,
            DesignKind::TargetDefinition {..} => super::target_editor::FLAGS,
            DesignKind::SolverCondition { .. } => solver_conditions::INVALIDATION,
            _ => INVALIDATION,
        };
        let invalidation = scopes.iter().map(|scope| (*scope).to_owned()).collect::<Vec<_>>();
        let mut history = self.edit_history().clone();
        history.record(Edit {
            before: expected, after: edit.revision_id, command_id: Some(edit.command_id),
            target: EditTarget::Archive {changed_ids: changed.changed_ids.clone(),undo_changed_ids:None,
                undo_invalidation: invalidation.clone(), redo_invalidation: invalidation.clone()},
        });
        let migration = (before["schema_version"] != SCHEMA).then(||
            json!({"from": before["schema_version"], "to": SCHEMA, "original_revision": expected}));
        edit.changed_ids = changed.changed_ids;
        edit.invalidation_set = Some(invalidation);
        edit.native_command = Some(NativeCommand::Design {forward,
            inverse: changed.inverse, schema_migration: migration, design_rules_editor});
        self.commit_edit(changed.document, edit, history)
    }

    /// @brief 첫 응답 뒤 같은 키로 조회하는 경우에도 이관한 원래 개정을 반환한다.
    pub(crate) fn committed_design_migration(&self, epoch: Uuid, key: &str) -> Result<Option<Value>>
    {
        let key = external_key(epoch,key)?;
        let record = self.state.receipts.get(&key).ok_or(Error::Integrity("설계 변경 영수증을 찾을 수 없습니다."))?;
        let Some(NativeCommand::Design {schema_migration,..}) = &record.native_command
        else
        {
            return Err(Error::Integrity("설계 변경 명령이 다른 영수증에 연결됐습니다."));
        };
        Ok(schema_migration.clone())
    }
}

fn design_edit(before: &Value, kind: DesignKind, payload: &Value, target_revision: Option<Uuid>) -> Result<DesignEdit>
{
    let mut document = before.clone();
    document["schema_version"] = json!(SCHEMA);
    let (changed_ids, inverse) = match kind
    {
        DesignKind::Board => replace_board(&mut document, payload)?,
        DesignKind::Set(entity) => edit_entity(&mut document, payload, entity, true)?,
        DesignKind::Remove(entity) => edit_entity(&mut document, payload, entity, false)?,
        DesignKind::Rule {kind, set} => rules::edit(&mut document, kind, payload, set)?,
        DesignKind::TargetConstraints => target::edit(&mut document, payload, target_revision)?,
        DesignKind::TargetDefinition {set} => super::target_editor::apply_definition(&mut document,payload,set,target_revision)?,
        DesignKind::SolverCondition {insert} => solver_conditions::edit(&mut document,payload,insert)?,
    };
    Ok(DesignEdit { document, changed_ids, inverse })
}

/// @brief 새 도체와 구속을 함께 적용하기 전에 도체 원문과 역명령을 만든다.
pub(super) fn change_drawing_geometry(document: &Value, command: &Value) -> Result<(Value,Value,Vec<Uuid>)>
{
    let kind = match command["type"].as_str()
    {
        Some("geometry.set") => DesignKind::Set(Entity::Geometry),
        Some("geometry.remove") => DesignKind::Remove(Entity::Geometry),
        _ => return Err(Error::Schema("지원하지 않는 그리기 이력입니다.")),
    };
    let result = design_edit(document,kind,&command["payload"],None)?;
    Ok((result.document,result.inverse,result.changed_ids))
}

/// @brief 보존한 정방향·역방향 설계 편집이 실제 개정과 일치하는지 재검증할 사본을 만든다.
pub(crate) fn apply_design_archive(before: &Value, operation: &Value, expected: &Value) -> Result<Value>
{
    if matches!(operation["type"].as_str(),Some(super::target_editor::SET | super::target_editor::REMOVE))
    {
        return super::target_editor::replay(before,operation,expected);
    }
    if operation["type"] == super::sketch::COMMAND
    {
        return super::sketch::replay(before,&operation["payload"]);
    }
    if operation["type"] == super::smart::COMMAND
    {
        return super::smart::replay(before,&operation["payload"]);
    }
    let (edit, refill) = copper::split(operation);
    if edit["type"] == super::canvas_edit::DRAW
    {
        return super::canvas_edit::drawing_replay(before,&edit["payload"],refill);
    }
    if edit["type"] == super::route::PATCH
    {
        return super::route::replay(before,&edit["payload"],refill);
    }
    let (inner, replay) = footprint_metadata::split(edit);
    let kind = inner["type"].as_str().and_then(DesignKind::archived).ok_or(Error::Unsupported("지원하지 않는 설계 명령입니다."))?;
    let revision = if matches!(kind, DesignKind::TargetConstraints)
    {
        Some(target::archived_revision(expected, &inner["payload"])?)
    }
    else
    {
        None
    };
    let mut changed = design_edit(before, kind, &inner["payload"], revision)?;
    if matches!(kind, DesignKind::Set(Entity::Geometry) | DesignKind::Remove(Entity::Geometry))
    {
        let affected = pattern::propagate(before, &mut changed.document)?;
        changed.changed_ids.extend(affected);
    }
    if let Some(trigger) = kind.copper_trigger(&changed.changed_ids)
    {
        if let Some(patches) = refill
        {
            copper::replay(before, &mut changed.document, patches)?;
        }
        else
        {
            copper::propagate(before, &mut changed.document, trigger)?;
        }
        footprint_metadata::update(before, &mut changed.document, replay)?;
    }
    super::constraints::validate(&changed.document)?;
    Ok(changed.document)
}

/// @brief 보존한 설계 편집의 직접 객체, 풋프린트와 파생 반복 사본의 순서를 복원한다.
pub(crate) fn archived_geometry_ids(operation: &Value, before: impl FnOnce() -> Result<Value>) -> Result<Option<Vec<Uuid>>>
{
    if matches!(operation["type"].as_str(),Some(super::target_editor::SET | super::target_editor::REMOVE))
    {
        return super::target_editor::command_id(operation).map(|id| Some(vec![id]));
    }
    if operation["type"] == super::sketch::COMMAND
    {
        return super::sketch::archive_ids(&operation["payload"]).map(Some);
    }
    if operation["type"] == super::smart::COMMAND
    {
        return super::smart::archive_ids(&operation["payload"]).map(Some);
    }
    let (edit, _) = copper::split(operation);
    if edit["type"] == super::canvas_edit::DRAW
    {
        return super::canvas_edit::drawing_ids(&edit["payload"]).map(Some);
    }
    if edit["type"] == super::route::PATCH
    {
        return super::route::patch_ids(&edit["payload"]).map(Some);
    }
    let (inner, replay) = footprint_metadata::split(edit);
    let field = match inner["type"].as_str()
    {
        Some("geometry.set") => &inner["payload"]["geometry"]["id"],
        Some("layer.set") => &inner["payload"]["layer"]["id"],
        Some("geometry.remove" | "layer.remove") => &inner["payload"]["id"],
        Some(target::COMMAND) => &inner["payload"]["target_id"],
        Some(solver_conditions::INSERT) => &inner["payload"]["record"]["id"],
        Some(solver_conditions::REMOVE) => &inner["payload"]["id"],
        _ => return Ok(None),
    };
    let mut changed = vec![uuid(field, "command.payload.id")?];
    if let Some(entries) = replay
    {
        changed.extend(footprint_metadata::changed_ids(rows(entries))?);
    }
    if matches!(inner["type"].as_str(), Some("geometry.set" | "geometry.remove"))
    {
        let before = before()?;
        if pattern::includes(&before, field.as_str().unwrap_or_default())?
        {
            let kind = inner["type"].as_str().and_then(DesignKind::parse).ok_or(Error::Integrity("반복 편집 명령 유형이 없습니다."))?;
            let mut direct = design_edit(&before, kind, &inner["payload"], None)?.document;
            for id in pattern::propagate(&before, &mut direct)?
            {
                if !changed.contains(&id)
                {
                    changed.push(id);
                }
            }
        }
    }
    Ok(Some(changed))
}

/// @brief 현재 설계의 보존 이력에서 외곽을 바꾼 두 기판 ID의 순서를 복원한다.
pub(crate) fn board_history_ids(before: &Value, after: &Value) -> Result<Vec<Uuid>>
{
    let mut changed = Vec::new();
    for board in [&before["board"], &after["board"]]
    {
        if !board.is_null()
        {
            let id = uuid(&board["id"], "board.id")?;
            if !changed.contains(&id)
            {
                changed.push(id);
            }
        }
    }
    Ok(changed)
}

/// @brief 기존 보존 파일의 실행 취소에서도 이관한 설계 스키마를 유지한다.
pub(super) fn design_history_schema(first: &Value, second: &Value) -> Result<Option<Value>>
{
    let (before, after) = if first["schema_version"] == SCHEMA { (second, first) } else { (first, second) };
    if before["schema_version"] == after["schema_version"] || after["schema_version"] != SCHEMA
    {
        return Ok(None);
    }
    let mut candidate = before.clone();
    candidate["schema_version"] = json!(SCHEMA);
    candidate["board"] = after["board"].clone();
    for key in ["nets", "materials", "stackup", "ports", "geometry", "connections", "manufacturing_profiles", "targets"]
    {
        candidate[key] = after[key].clone();
    }
    if let Some(pcb) = after.get("pcb")
    {
        candidate["pcb"] = pcb.clone();
    }
    Ok((editable_archive_hash(&candidate)? == editable_archive_hash(after)?).then(|| json!(SCHEMA)))
}

fn replace_board(document: &mut Value, payload: &Value) -> Result<(Vec<Uuid>, Value)>
{
    require_fields(payload, &["board"], &[], "command.payload")?;
    let previous = document["board"].clone();
    let mut replacement = payload["board"].clone();
    if replacement.is_null()
    {
        if ["stackup", "geometry", "ports"].iter().any(|key| !rows(&document[*key]).is_empty())
        {
            return Err(Error::Schema("적층, 패턴과 포트를 저장하려면 기판이 필요합니다.").at_field("board"));
        }
        if document.get("pcb").is_some()
        {
            return Err(Error::Schema("PCB 기능을 저장하려면 실제 기판 원본이 필요합니다.").at_field("board"));
        }
    }
    else
    {
        require_fields(&replacement, &["id", "frame_id", "outline", "thickness_convention"], &["name", "cutouts"], "board")?;
        let id = uuid(&replacement["id"], "board.id")?.to_string();
        if previous["id"] != id && (occupied(document, &id) || document["parameters"].get(&id).is_some())
        {
            return Err(Error::Conflict("기판 ID가 다른 객체 ID와 충돌합니다.").at_field("board.id"));
        }
        if replacement.get("cutouts") != previous.get("cutouts")
        {
            return Err(Error::Unsupported("기판 절삭은 PCB 전용 원자 편집으로 변경하십시오.").at_field("board.cutouts"));
        }
        if let Some(name) = replacement.get("name")
        {
            let valid = name.as_str().is_some_and(|text| !text.is_empty() && text.chars().count() <= 256
                && text.trim() == text && !text.chars().any(char::is_control));
            if !valid
            {
                return Err(Error::Schema("이름은 앞뒤 공백과 제어 문자가 없는 1~256자여야 합니다.").at_field("board.name"));
            }
        }
        let frame = uuid(&replacement["frame_id"], "board.frame_id")?.to_string();
        if !document["frames"].as_object().into_iter().flat_map(|frames| frames.values()).any(|row| row["id"] == frame)
        {
            return Err(Error::Schema("참조한 설계 객체가 없거나 제거되었습니다.").at_field("board.frame_id"));
        }
        if replacement["thickness_convention"] != "finished"
        {
            return Err(Error::Unsupported("현재 완성 적층 두께 규약만 지원합니다.").at_field("board.thickness_convention"));
        }
        validate_outline(document, &mut replacement["outline"])?;
    }
    let changed = board_history_ids(&json!({"board": previous}), &json!({"board": replacement}))?;
    document["board"] = replacement;
    if let Some(setup) = document["extensions"].get(crate::physical_setup::KEY)
    {
        crate::physical_setup::validate(document, setup)?;
    }
    Ok((changed, json!({"type": "board.set", "payload": {"board": previous}})))
}

fn validate_outline(document: &Value, outline: &mut Value) -> Result<()>
{
    match outline["kind"].as_str()
    {
        Some("rectangle") =>
        {
            require_fields(outline, &["kind", "width", "height"], &[], "board.outline")?;
            for name in ["width", "height"]
            {
                length(document, &mut outline[name], &format!("board.outline.{name}"), true)?;
            }
        }
        Some("circle") =>
        {
            require_fields(outline, &["kind", "center", "radius"], &[], "board.outline")?;
            point(document, &mut outline["center"], "board.outline.center")?;
            length(document, &mut outline["radius"], "board.outline.radius", true)?;
        }
        Some("polygon") =>
        {
            require_fields(outline, &["kind", "outer"], &[], "board.outline")?;
            let outer = outline["outer"].as_array_mut().filter(|points| (3..=64).contains(&points.len()))
                .ok_or_else(|| Error::Geometry("각 loop는 3점 이상이고 외곽과 구멍의 합계는 최대 64점입니다.").at_field("board.outline"))?;
            let points = outer.iter_mut().enumerate().map(|(index, raw)| point(document, raw, &format!("board.outline.outer[{index}]")))
                .collect::<Result<Vec<_>>>()?;
            if let Some(points) = points.into_iter().collect::<Option<Vec<_>>>()
            {
                let closed = points.first() == points.last();
                let shape = Polygon::new(LineString::new(points), Vec::new());
                if closed || !shape.is_valid() || shape.unsigned_area() <= 0.0
                {
                    return Err(Error::Geometry("다각형 기판의 외곽 경계와 면적을 확인하십시오.").at_field("board.outline"));
                }
            }
        }
        _ => return Err(Error::Unsupported("기판 외곽은 rectangle 또는 circle이어야 합니다.").at_field("board.outline.kind")),
    }
    Ok(())
}

fn point(document: &Value, raw: &mut Value, field: &str) -> Result<Option<Coord>>
{
    let points = raw.as_array_mut().filter(|points| points.len() == 2).ok_or_else(||
        Error::at_path("E_SCHEMA", "평면 좌표에는 길이 수량 두 개가 필요합니다.", field))?;
    let x = length(document, &mut points[0], &format!("{field}[0]"), false)?;
    let y = length(document, &mut points[1], &format!("{field}[1]"), false)?;
    Ok(x.zip(y).map(|(x,y)| Coord {x,y}))
}

fn length(document: &Value, raw: &mut Value, field: &str, positive: bool) -> Result<Option<f64>>
{
    scalar(document, raw, "length", field, if positive { NumericRule::Positive } else { NumericRule::Any })
}

#[derive(Clone, Copy)]
enum NumericRule
{
    Any,
    Positive,
    Nonnegative,
}

/// @brief 서류에 명시한 SI와 매개변수 결합을 유지한 채 차원 및 정의역을 검증한다.
fn scalar(document: &Value, raw: &mut Value, dimension: &str, field: &str, rule: NumericRule) -> Result<Option<f64>>
{
    let quantity = if raw.as_object().is_some_and(|object| object.len() == 1 && object.contains_key("parameter_id"))
    {
        let id = uuid(&raw["parameter_id"], &format!("{field}.parameter_id"))?;
        document["parameters"][id.to_string()].get("quantity").ok_or_else(|| Error::at_path("E_SCHEMA", "참조한 매개변수가 없습니다.", field))?
    }
    else
    {
        *raw = checked_quantity(raw, field)?;
        raw
    };
    if quantity["dimension"] != dimension
    {
        return Err(Error::at_path("E_UNIT", "필드의 물리 차원과 수량이 일치하지 않습니다.", field));
    }
    let value = quantity["value_si"].as_f64();
    if value.is_some_and(|number| match rule {
        NumericRule::Any => false,
        NumericRule::Positive => number <= 0.0,
        NumericRule::Nonnegative => number < 0.0,
    })
    {
        return Err(Error::at_path("E_SCHEMA", "수량이 허용된 양수 또는 비음수 범위를 벗어났습니다.", field));
    }
    Ok(value)
}

fn edit_entity(document: &mut Value, payload: &Value, entity: Entity, set: bool) -> Result<(Vec<Uuid>, Value)>
{
    let kind = entity.name();
    let collection = entity.collection();
    require_fields(payload, &[if set { kind } else { "id" }], &[], "command.payload")?;
    let id = if set
    {
        uuid(&payload[kind]["id"], &format!("command.payload.{kind}.id"))?
    }
    else
    {
        uuid(&payload["id"], "command.payload.id")?
    };
    let key = id.to_string();
    let current = rows(&document[collection]).iter().find(|row| row["id"] == key).cloned();
    let replacement = if set
    {
        let mut value = payload[kind].clone();
        let name = if entity == Entity::Geometry && value.get("name").is_none()
        {
            None
        }
        else
        {
            Some(value["name"].as_str().filter(|name| !name.trim().is_empty() && name.chars().count() <= 256 && !name.contains('\0'))
                .ok_or_else(|| Error::at_path("E_SCHEMA", "설계 문자열이 유효하지 않습니다.", &format!("{collection}.name")))?)
        };
        if current.is_none() && (occupied(document, &key) || document["parameters"].get(&key).is_some())
        {
            return Err(Error::at_path("E_CONFLICT", "설계 ID가 다른 객체 ID와 충돌합니다.", &format!("{collection}.id")));
        }
        if name.is_some_and(|name| rows(&document[collection]).iter().any(|row| row["id"] != key && row["name"] == name))
        {
            return Err(Error::at_path("E_CONFLICT", "동일 collection의 이름이 중복됩니다.", &format!("{collection}.name")));
        }
        if entity == Entity::Port && current.is_none() && rows(&document["ports"]).len() >= 12
        {
            return Err(Error::Unsupported("현재 설계는 최대 12개의 lumped 급전을 지원합니다.").at_field("ports"));
        }
        match entity
        {
            Entity::Net => require_fields(&value, &["id", "name"], &[], collection)?,
            Entity::Material => stack::material(document, &mut value, &format!("{collection}.{key}"))?,
            Entity::Layer => stack::layer(document, &mut value, &format!("{collection}.{key}"))?,
            Entity::Port => port::validate(document, &mut value, &format!("{collection}.{key}"))?,
            Entity::Geometry => geometry::validate(document, &mut value, &format!("{collection}.{key}"))?,
        }
        Some(value)
    }
    else
    {
        if current.is_none()
        {
            return Err(Error::Schema("제거할 설계 객체가 없습니다.").at_field("command.payload.id"));
        }
        match entity
        {
            Entity::Net => net_references(document, &key)?,
            Entity::Material => stack::material_references(document, &key)?,
            Entity::Layer => stack::layer_references(document, &key)?,
            Entity::Port => port::references(document, &key)?,
            Entity::Geometry => geometry::references(document, &key)?,
        }
        None
    };

    if entity == Entity::Geometry
    {
        geometry_dependencies::check(document, &key, current.as_ref(), replacement.as_ref())?;
    }
    let entries = document[collection].as_array_mut().ok_or(Error::Schema("설계 객체 목록이 필요합니다."))?;
    entries.retain(|row| row["id"] != key);
    if let Some(replacement) = replacement
    {
        entries.push(replacement);
        if entity == Entity::Layer
        {
            entries.sort_by_key(|row| row["order"].as_u64());
        }
        else
        {
            entries.sort_by(|left,right| left["id"].as_str().cmp(&right["id"].as_str()));
        }
        check_count(document, collection)?;
    }
    if matches!(entity, Entity::Layer | Entity::Geometry)
    {
        stack::validate_layers(document)?;
    }
    let inverse = current.map_or_else(|| json!({"type": DesignKind::Remove(entity).command(), "payload": {"id": id}}),
        |row| json!({"type": DesignKind::Set(entity).command(), "payload": {kind: row}}));
    Ok((vec![id], inverse))
}

fn net_references(document: &Value, id: &str) -> Result<()>
{
    for row in rows(&document["geometry"])
    {
        if row["net_id"] == id
        {
            return Err(missing_reference("geometry", row, "net_id"));
        }
    }
    if rows(&document["pcb"]["holes"]).iter().any(|hole| hole["plating"]["net_id"] == id)
    {
        return Err(Error::Schema("도금 홀에서 참조하는 네트를 제거할 수 없습니다.").at_field("pcb.holes.plating.net_id"));
    }
    Ok(())
}

fn missing_reference(collection: &str, row: &Value, attribute: &str) -> Error
{
    Error::at_path("E_SCHEMA", "참조한 설계 객체가 없거나 제거되었습니다.",
        &format!("{collection}.{}.{attribute}", row["id"].as_str().unwrap_or_default()))
}

pub(super) fn check_count(document: &Value, collection: &str) -> Result<()>
{
    if rows(&document["geometry"]).len() > 10_000
    {
        return Err(Error::Resource("2D 형상 수 상한 10000개를 초과했습니다.").at_field("geometry"));
    }
    let common = ["materials", "stackup", "nets", "ports"].iter().map(|name| rows(&document[*name]).len()).sum::<usize>();
    if common > 256
    {
        return Err(Error::at_path("E_RESOURCE", "형상 외 설계 객체 수 상한 256개를 초과했습니다.", collection));
    }
    if document.get("pcb").is_some() || document["board"].get("cutouts").is_some()
    {
        let pcb = document["pcb"].as_object().into_iter().flat_map(|collections| collections.values()).map(|value| rows(value).len()).sum::<usize>();
        if common + pcb + rows(&document["board"]["cutouts"]).len() + rows(&document["geometry"]).len() > 256
        {
            return Err(Error::Resource("PCB를 포함한 설계 객체 상한 256개를 초과했습니다.").at_field("pcb"));
        }
    }
    Ok(())
}

/// @brief 설계 명령에서 출처 문자열의 길이와 원문을 같은 규칙으로 검증한다.
pub(in crate::project) fn validate_strings(value: &Value, path: &str) -> Result<()>
{
    let list = value.as_array().filter(|list| list.len() <= 128).ok_or_else(||
        Error::at_path("E_RESOURCE", "출처 또는 가정 목록은 최대 128개여야 합니다.", path))?;
    for item in list
    {
        let text = item.as_str().filter(|text| !text.trim().is_empty() && text.chars().count() <= 1024 && !text.contains('\0'))
            .ok_or_else(|| Error::at_path("E_SCHEMA", "설계 문자열이 유효하지 않습니다.", path))?;
        if text.len() > 4096
        {
            return Err(Error::at_path("E_RESOURCE", "설계 문자열의 UTF-8 길이가 상한을 초과합니다.", path));
        }
    }
    Ok(())
}

fn require_fields(value: &Value, required: &[&str], optional: &[&str], path: &str) -> Result<()>
{
    if value.as_object().is_some_and(|row| required.iter().all(|key| row.contains_key(*key)) &&
        row.keys().all(|key| required.contains(&key.as_str()) || optional.contains(&key.as_str())))
    {
        return Ok(());
    }
    Err(Error::at_path("E_SCHEMA", "설계 객체의 필드가 다릅니다.", path))
}

fn uuid(value: &Value, path: &str) -> Result<Uuid>
{
    value.as_str().and_then(|id| Uuid::parse_str(id).ok().filter(|key| key.to_string() == id))
        .ok_or_else(|| Error::at_path("E_SCHEMA", "정규 UUID 문자열이 필요합니다.", path))
}

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

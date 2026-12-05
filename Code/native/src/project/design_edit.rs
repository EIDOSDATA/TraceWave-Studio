//! @brief 기판 외곽과 네트 명령에서 원래 참조와 검증한 값을 한 개정에 저장한다.

use super::{Edit, EditTarget, NativeCommand, PendingEdit, Project, editable_archive_hash, external_key};
use super::parameter_edit::{checked_quantity, has_active_pour, occupied};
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
    NetSet,
    NetRemove,
}

impl DesignKind
{
    pub(crate) const COMMANDS: &[&str] = &["board.set", "net.set", "net.remove"];

    pub(crate) fn parse(name: &str) -> Option<Self>
    {
        match name
        {
            "board.set" => Some(Self::Board),
            "net.set" => Some(Self::NetSet),
            "net.remove" => Some(Self::NetRemove),
            _ => None,
        }
    }

    fn command(self) -> &'static str
    {
        match self
        {
            Self::Board => "board.set",
            Self::NetSet => "net.set",
            Self::NetRemove => "net.remove",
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
    pub(super) fn commit_design(&mut self, mut edit: PendingEdit, expected: Uuid, kind: DesignKind, payload: &Value)
        -> Result<MoveReceipt>
    {
        if let Some(receipt) = self.replay_or_check(edit.request_key, edit.command_id, expected, &edit.request_hash)?
        {
            return Ok(receipt);
        }
        let before = self.read_revision(expected)?;
        let changed = design_edit(&before, kind, payload)?;
        let invalidation = INVALIDATION.iter().map(|scope| (*scope).to_owned()).collect::<Vec<_>>();
        let mut history = self.edit_history().clone();
        history.record(Edit {
            before: expected, after: edit.revision_id, command_id: Some(edit.command_id),
            target: EditTarget::Archive {changed_ids: changed.changed_ids.clone(),
                undo_invalidation: invalidation.clone(), redo_invalidation: invalidation.clone()},
        });
        let migration = (before["schema_version"] != SCHEMA).then(||
            json!({"from": before["schema_version"], "to": SCHEMA, "original_revision": expected}));
        edit.changed_ids = changed.changed_ids;
        edit.invalidation_set = Some(invalidation);
        edit.native_command = Some(NativeCommand::Design {forward: json!({"type": kind.command(), "payload": payload}),
            inverse: changed.inverse, schema_migration: migration});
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

fn design_edit(before: &Value, kind: DesignKind, payload: &Value) -> Result<DesignEdit>
{
    let mut document = before.clone();
    document["schema_version"] = json!(SCHEMA);
    let (changed_ids, inverse) = match kind
    {
        DesignKind::Board => replace_board(&mut document, payload)?,
        DesignKind::NetSet => edit_net(&mut document, payload, true)?,
        DesignKind::NetRemove => edit_net(&mut document, payload, false)?,
    };
    Ok(DesignEdit { document, changed_ids, inverse })
}

/// @brief 보존한 정방향·역방향 설계 편집이 실제 개정과 일치하는지 재검증할 사본을 만든다.
pub(crate) fn apply_design_archive(before: &Value, operation: &Value) -> Result<Value>
{
    let kind = operation["type"].as_str().and_then(DesignKind::parse).ok_or(Error::Unsupported("지원하지 않는 설계 명령입니다."))?;
    Ok(design_edit(before, kind, &operation["payload"])?.document)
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
    candidate["nets"] = after["nets"].clone();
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
    if (previous["outline"] != replacement["outline"] || previous["frame_id"] != replacement["frame_id"])
        && has_active_pour(document)
    {
        return Err(Error::Unsupported("활성 구리면의 재채움을 검증한 뒤 기판 외곽 변경을 적용할 수 있습니다.").at_field("board.outline"));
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
    if quantity["dimension"] != "length"
    {
        return Err(Error::at_path("E_UNIT", "필드의 물리 차원과 수량이 일치하지 않습니다.", field));
    }
    let value = quantity["value_si"].as_f64();
    if positive && value.is_some_and(|number| number <= 0.0)
    {
        return Err(Error::at_path("E_SCHEMA", "수량이 허용된 양수 또는 비음수 범위를 벗어났습니다.", field));
    }
    Ok(value)
}

fn edit_net(document: &mut Value, payload: &Value, set: bool) -> Result<(Vec<Uuid>, Value)>
{
    let id = if set
    {
        require_fields(payload, &["net"], &[], "command.payload")?;
        require_fields(&payload["net"], &["id", "name"], &[], "nets")?;
        uuid(&payload["net"]["id"], "command.payload.net.id")?
    }
    else
    {
        require_fields(payload, &["id"], &[], "command.payload")?;
        uuid(&payload["id"], "command.payload.id")?
    };
    let key = id.to_string();
    let current = rows(&document["nets"]).iter().find(|row| row["id"] == key).cloned();
    if set
    {
        let name = payload["net"]["name"].as_str().filter(|name| !name.trim().is_empty() && name.chars().count() <= 256 && !name.contains('\0'))
            .ok_or_else(|| Error::Schema("설계 문자열이 유효하지 않습니다.").at_field("nets.name"))?;
        if current.is_none() && (occupied(document, &key) || document["parameters"].get(&key).is_some())
        {
            return Err(Error::Conflict("설계 ID가 다른 객체 ID와 충돌합니다.").at_field("nets.id"));
        }
        if rows(&document["nets"]).iter().any(|row| row["id"] != key && row["name"] == name)
        {
            return Err(Error::Conflict("동일 collection의 이름이 중복됩니다.").at_field("nets.name"));
        }
    }
    else
    {
        if current.is_none()
        {
            return Err(Error::Schema("제거할 설계 객체가 없습니다.").at_field("command.payload.id"));
        }
        for row in rows(&document["geometry"])
        {
            if row["net_id"] == key
            {
                return Err(Error::at_path("E_SCHEMA", "참조한 설계 객체가 없거나 제거되었습니다.",
                    &format!("geometry.{}.net_id", row["id"].as_str().unwrap_or_default())));
            }
        }
        if rows(&document["pcb"]["holes"]).iter().any(|hole| hole["plating"]["net_id"] == key)
        {
            return Err(Error::Schema("도금 홀에서 참조하는 네트를 제거할 수 없습니다.").at_field("pcb.holes.plating.net_id"));
        }
    }
    let nets = document["nets"].as_array_mut().ok_or(Error::Schema("네트 목록이 필요합니다."))?;
    nets.retain(|row| row["id"] != key);
    if set
    {
        nets.push(payload["net"].clone());
        nets.sort_by(|left,right| left["id"].as_str().cmp(&right["id"].as_str()));
        let common = ["materials", "stackup", "nets", "ports"].iter().map(|name| rows(&document[*name]).len()).sum::<usize>();
        if common > 256
        {
            return Err(Error::Resource("형상 외 설계 객체 수 상한 256개를 초과했습니다.").at_field("nets"));
        }
        if document.get("pcb").is_some() || document["board"].get("cutouts").is_some()
        {
            let pcb = document["pcb"].as_object().into_iter().flat_map(|collections| collections.values()).map(|value| rows(value).len()).sum::<usize>();
            if common + pcb + rows(&document["board"]["cutouts"]).len() + rows(&document["geometry"]).len() > 256
            {
                return Err(Error::Resource("PCB를 포함한 설계 객체 상한 256개를 초과했습니다.").at_field("pcb"));
            }
        }
    }
    let inverse = current.map_or_else(|| json!({"type": "net.remove", "payload": {"id": id}}),
        |net| json!({"type": "net.set", "payload": {"net": net}}));
    Ok((vec![id], inverse))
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

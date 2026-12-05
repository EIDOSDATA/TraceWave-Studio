//! @brief 봉인한 계산 개정에서 부모 방향으로 실제 도체 편집과 복원 기록을 읽는다.

use super::{NativeCommand, Project, solver_conditions::rows, solver_evidence_sources::changed_fields};
use crate::{Error, Result, archive::original_edit_commands, canonical_bytes, canonical_hash, history::Direction, physical_setup::identity};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

const PAGE_REVISIONS: usize = 12;
const PAGE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_OFFSET: usize = 2048;

enum CommandLink<'a>
{
    Original {id: Uuid, record: &'a Value},
    Live(&'a super::ReceiptRecord),
}

impl Project
{
    /// @brief 결과보다 나중의 편집은 제외하고 소유한 부모 개정과 명령만 따라간다.
    pub(super) fn solver_edit_history(&self, initial: &Value, object: Uuid, offset: usize) -> Result<Value>
    {
        if offset > MAX_OFFSET
        {
            return Err(Error::Schema("편집 이력의 개정 위치가 범위를 벗어났습니다."));
        }
        let archived = original_edit_commands(&self.root)?;
        let live: BTreeMap<_,_> = self.edit_receipts().map(|record| (record.command_id,record)).collect();
        let mut by_revision = BTreeMap::<Uuid,CommandLink<'_>>::new();
        for (&id,record) in &archived
        {
            if record["project_id"] == json!(self.id())
                && by_revision.insert(identity(&record["new_revision"])?,CommandLink::Original {id,record}).is_some()
            {
                return Err(Error::Integrity("보존된 두 명령이 같은 해석 부모 방향에 연결됩니다."));
            }
        }
        for (&id,record) in &live
        {
            if !archived.contains_key(&id) && by_revision.insert(record.receipt.new_revision,CommandLink::Live(record)).is_some()
            {
                return Err(Error::Integrity("같은 해석 부모 방향에 겹치는 명령 영수증이 있습니다."));
            }
        }
        let mut rows = Vec::new();
        let mut document = initial.clone();
        let mut revision = identity(&document["revision_id"])?;
        let mut examined = 0;
        let mut bytes = 0;
        let mut seen = BTreeSet::from([revision]);
        while let Some(parent) = super::solver_conditions::rows(&document["parent_revision_ids"]).first()
        {
            let parent = identity(parent)?;
            if !seen.insert(parent)
            {
                return Err(Error::Integrity("봉인 개정의 부모 연결이 순환합니다."));
            }
            let Some(reference) = self.state.revisions.get(&parent) else
            {
                return Ok(page(rows,"unavailable",None,Some(parent)));
            };
            let command = by_revision.get(&revision);
            if let Some(CommandLink::Original {record,..}) = command
                && (record["old_revision"] != json!(parent) || record["previous_artifact"]["sha256"] != reference.sha256
                    || record["previous_artifact"]["bytes"] != reference.bytes)
            {
                return Err(Error::Integrity("봉인 개정의 부모와 편집 명령 연결이 다릅니다."));
            }
            if let Some(CommandLink::Live(record)) = command
                && (record.receipt.project_id != self.id() || record.receipt.revision_hash != canonical_hash(&document)?)
            {
                return Err(Error::Integrity("편집 영수증과 결과에 연결한 계산 개정의 소유자 또는 해시가 다릅니다."));
            }
            if examined >= offset && (examined-offset >= PAGE_REVISIONS
                || (examined > offset && bytes + reference.bytes > PAGE_BYTES))
            {
                return Ok(page(rows,"continued",Some(examined),None));
            }
            let previous = if examined < offset && offset-examined > 1
                && let Some(CommandLink::Original {record,..}) = by_revision.get(&parent)
            {
                json!({"revision_id":parent,"parent_revision_ids":[record["old_revision"]]})
            }
            else
            {
                self.read_revision(parent)?
            };
            if examined >= offset
            {
                let before = shape(&previous,object);
                let after = shape(&document,object);
                if before != after
                {
                    let (id,kind,history) = command_fields(command,&live,&archived);
                    let mut row = changed(before,after)?;
                    row["revision_id"] = json!(revision);
                    row["parent_revision_id"] = json!(parent);
                    row["command_id"] = id;
                    row["command_type"] = kind;
                    row["history_action"] = history;
                    rows.push(row);
                }
                bytes += reference.bytes;
            }
            examined += 1;
            document = previous;
            revision = parent;
        }
        if examined < offset
        {
            return Err(Error::Schema("편집 이력의 요청 위치에 개정이 없습니다."));
        }
        Ok(page(rows,"complete",None,None))
    }
}

fn shape(document: &Value, id: Uuid) -> Option<&Value>
{
    rows(&document["geometry"]).iter().find(|shape| shape["id"] == json!(id))
}

fn page(rows: Vec<Value>, status: &str, next: Option<usize>, boundary: Option<Uuid>) -> Value
{
    json!({"rows":rows,"status":status,"next_offset":next,"boundary_revision_id":boundary})
}

fn command_fields(link: Option<&CommandLink<'_>>, live: &BTreeMap<Uuid,&super::ReceiptRecord>,
    archived: &BTreeMap<Uuid,Value>) -> (Value,Value,Value)
{
    match link
    {
        Some(CommandLink::Original {id,record}) => (json!(id),operation_kind(&record["command"]),record["history_action"].clone()),
        Some(CommandLink::Live(record)) =>
        {
            if let Some(action) = &record.history_action
            {
                let undo = matches!(action.direction,Direction::Undo);
                let kind = action.target_command.and_then(|target| live.get(&target).map(|record| native_kind(record,undo))
                    .or_else(|| archived.get(&target).map(|record| operation_kind(&record[if undo {"inverse_command"} else {"command"}]))))
                    .unwrap_or_default();
                return (json!(record.command_id),kind,json!({"direction":action.direction,"target_command_id":action.target_command}));
            }
            (json!(record.command_id),native_kind(record,false),Value::Null)
        }
        None => (Value::Null,Value::Null,Value::Null),
    }
}

fn operation_kind(command: &Value) -> Value
{
    if command["type"] == "pcb.features.replay"
    {
        return command["payload"]["command"]["type"].clone();
    }
    command["type"].clone()
}

fn native_kind(record: &super::ReceiptRecord, inverse: bool) -> Value
{
    match &record.native_command
    {
        Some(NativeCommand::Design {forward,inverse:back,..} | NativeCommand::Parameter {forward,inverse:back,..}
            | NativeCommand::PcbFeatures {forward,inverse:back,..} | NativeCommand::Precision {forward,inverse:back,..}
            | NativeCommand::TargetEditor {forward,inverse:back,..}) =>
            operation_kind(if inverse {back} else {forward}),
        Some(NativeCommand::Template {..}) => json!(super::template::ARCHIVE_COMMAND),
        Some(NativeCommand::PcbImport {..}) => json!("pcb.features.replace"),
        Some(NativeCommand::PcbSelection) => json!("pcb_stackup.apply"),
        None => json!("geometry.set"),
        _ => Value::Null,
    }
}

fn changed(before: Option<&Value>,after: Option<&Value>) -> Result<Value>
{
    let action = if before.is_none() {"added"} else if after.is_none() {"removed"} else {"edited"};
    let before = before.unwrap_or(&Value::Null);
    let after = after.unwrap_or(&Value::Null);
    let keys = changed_fields(before,after);
    let values = |row: &Value| -> Result<Value> {
        let mut selected = serde_json::Map::new();
        for key in &keys
        {
            if let Some(value) = row.get(key)
            {
                let size = canonical_bytes(value)?.len();
                let item = if size <= 512 {value.clone()} else {json!({"content_sha256":canonical_hash(value)?,"bytes":size})};
                selected.insert(key.clone(),item);
            }
        }
        Ok(Value::Object(selected))
    };
    Ok(json!({"action":action,"fields":keys,"before":values(before)?,"after":values(after)?}))
}

//! @brief 봉인한 계산 개정에서 부모 방향으로 실제 도체 편집과 복원 기록을 읽는다.

use super::{NativeCommand, Project, solver_conditions::rows, solver_evidence_sources::changed_fields};
use crate::{Error, Result, archive::original_edit_commands, canonical_bytes, canonical_hash, history::Direction, physical_setup::identity};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

mod command;
mod desktop;
#[cfg(test)]
mod tests;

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
        self.edit_history_page(initial, object, offset, false)
    }

    /// @brief 데스크톱에서만 부모 구간과 개별 편집의 출처 근거를 추가한다.
    pub(super) fn edit_history_page(&self, initial: &Value, object: Uuid, offset: usize, desktop: bool) -> Result<Value>
    {
        if offset > MAX_OFFSET
        {
            return Err(Error::Schema("편집 이력의 개정 위치가 범위를 벗어났습니다."));
        }
        let archived = original_edit_commands(&self.root)?;
        let mut command_ids = BTreeSet::new();
        let mut by_revision = BTreeMap::<Uuid,CommandLink<'_>>::new();
        for (&id,record) in &archived
        {
            if record["project_id"] == json!(self.id())
                && by_revision.insert(identity(&record["new_revision"])?,CommandLink::Original {id,record}).is_some()
            {
                return Err(Error::Integrity("보존된 두 명령이 같은 해석 부모 방향에 연결됩니다."));
            }
        }
        for record in self.edit_receipts()
        {
            if !command_ids.insert(record.command_id)
            {
                return Err(Error::Integrity("하나의 편집 명령에 영수증이 둘 이상 있습니다."));
            }
            if !archived.contains_key(&record.command_id)
                && by_revision.insert(record.receipt.new_revision, CommandLink::Live(record)).is_some()
            {
                return Err(Error::Integrity("같은 해석 부모 방향에 겹치는 명령 영수증이 있습니다."));
            }
        }
        let finish = |mut result: Value, examined: usize|
        {
            if desktop
            {
                result["offset"] = json!(offset);
                result["examined"] = json!(examined.saturating_sub(offset));
                if result["next_offset"].as_u64().is_some_and(|next| next > MAX_OFFSET as u64)
                {
                    result["status"] = json!("limited");
                    result["next_offset"] = Value::Null;
                }
            }
            result
        };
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
                return Ok(finish(page(rows, "unavailable", None, Some(parent)), examined));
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
                return Ok(finish(page(rows, "continued", Some(examined), None), examined));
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
                    let (id, kind, history) = command::fields(command, &by_revision)?;
                    let mut row = changed(before,after)?;
                    row["revision_id"] = json!(revision);
                    row["parent_revision_id"] = json!(parent);
                    row["command_id"] = id;
                    row["command_type"] = kind;
                    row["history_action"] = history;
                    if desktop
                    {
                        row["desktop"] = desktop::context(&previous, &document, object, examined + 1, command)?;
                    }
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
        Ok(finish(page(rows, "complete", None, None), examined))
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

/// @brief 도체의 변경 필드를 정렬하고 큰 값은 원문 해시와 크기로 남긴다.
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

//! @brief 프로젝트의 저장본과 현재 개정에 연결된 출처와 이력을 읽는다.

use super::{NativeCommand, Project, ReceiptRecord, RETENTION_SECONDS, canvas_scene::labels,
    solver_conditions::rows};
use crate::{Error, Result, archive::original_edit_commands};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

mod records;
mod recovery;
pub(super) use records::display;

pub(crate) const METHOD: &str = "project.evidence";
pub(crate) const PROFILE: &str = "rfad.project-evidence/0.1";
const RECENT: usize = 24;

impl Project
{
    /// @brief 저장한 목표 원문과 현재 적용 이력의 기준 개정을 구분해 화면에 제공한다.
    pub fn desktop_target_evidence(&self, expected: Uuid, target: Uuid) -> Result<Value>
    {
        if expected != self.saved_revision()
        {
            return Err(Error::Conflict("목표 출처의 저장 개정이 바뀌었습니다."));
        }
        let saved = self.read_revision(expected)?;
        let records = records::adopted(&saved,Some(target))?;
        let (history,history_context,history_total) = self.evidence_history(&saved,Some(target))?;
        Ok(json!({"saved_revision":expected,"history_revision":self.head(),"records":records,
            "history":history,"history_context":history_context,"history_total":history_total}))
    }

    /// @brief 현재 개정, 저장 개정, 출처 및 복구 차이를 읽기 전용으로 조회한다.
    pub(crate) fn project_evidence(&self, expected: Uuid, target: Option<Uuid>) -> Result<Value>
    {
        if expected != self.head()
        {
            return Err(Error::Conflict("출처 조회의 기준 개정이 변경됐습니다."));
        }
        let current = self.read_revision(expected)?;
        let saved = if expected == self.saved_revision()
        {
            None
        }
        else
        {
            Some(self.read_revision(self.saved_revision())?)
        };
        let saved = saved.as_ref().unwrap_or(&current);
        let records = records::adopted(&current, target)?;
        let (history, history_context, history_total) = self.evidence_history(&current, target)?;
        let mut recovery = vec![json!(["개정", saved["revision_id"], current["revision_id"]]),
            json!(["프로젝트 이름", saved["metadata"]["name"], current["metadata"]["name"]])];
        for (key, caption) in [("geometry","형상"),("stackup","적층"),("ports","급전"),("targets","목표")]
        {
            let before = &saved[key];
            let after = &current[key];
            let status = if before == after {"동일"} else {"내용 변경"};
            recovery.push(json!([caption, rows(before).len().to_string(), format!("{} ({status})", rows(after).len())]));
        }
        Ok(json!({"project_id": self.id(), "revision_id": expected, "records": records, "history": history,
            "history_context": history_context, "history_total": history_total, "redo_count": self.edit_history().redo.len(),
            "recovery": recovery, "recovery_details": recovery::details(saved,&current)?, "saved_revision": self.saved_revision()}))
    }

    /// @brief 현재 취소 목록을 따라가며 원래 명령과 실제 접수 시각을 표시한다.
    fn evidence_history(&self, document: &Value, target: Option<Uuid>) -> Result<(Vec<Value>,Vec<Value>,usize)>
    {
        let edits = &self.edit_history().undo;
        if edits.is_empty()
        {
            return Ok((Vec::new(),Vec::new(),0));
        }
        let archived = original_edit_commands(&self.root)?;
        let live: BTreeMap<_,_> = self.edit_receipts().map(|record| (record.receipt.new_revision,record)).collect();
        let command_revisions: BTreeMap<_,_> = archived.values().filter_map(|record| {
            record["new_revision"].as_str().map(|id| (id,record))
        }).collect();
        let geometry = rows(&document["geometry"]);
        let mut names = labels(geometry)?;
        names.extend(rows(&document["ports"]).iter().chain(rows(&document["targets"])).filter_map(|row| {
            Some((row["id"].as_str()?.to_owned(),row["name"].as_str()?.to_owned()))
        }));
        let stored_names: BTreeMap<_,_> = geometry.iter().filter_map(|row| {
            Some((row["id"].as_str()?,row["name"].as_str()?))
        }).collect();
        let target_id = target.map(|id| id.to_string());
        let mut count = 0;
        let mut history = Vec::new();
        let mut context = Vec::new();
        let limit = if target.is_some() {edits.len()} else {RECENT};
        for edit in edits.iter().rev().take(limit)
        {
            let archived = command_revisions.get(edit.after.to_string().as_str()).copied();
            let live = live.get(&edit.after).copied();
            let command = if let Some(record) = archived
            {
                record["command"].clone()
            }
            else if let Some(record) = live
            {
                self.evidence_native_command(record)?
            }
            else
            {
                continue;
            };
            let kind = text(&command["type"],"기록 없음");
            let payload = &command["payload"];
            let id = payload.get("id").or_else(|| payload.get("instance_id"))
                .or_else(|| payload.get("target_id")).unwrap_or(&payload["target"]["id"]).as_str().unwrap_or("");
            if let Some(target) = &target_id
                && (id != target || !matches!(kind,"target.set" | "target.remove" | "target.constraints.set"))
            {
                continue;
            }
            count += 1;
            if history.len() == RECENT
            {
                continue;
            }
            let label = stored_names.get(id).copied().filter(|name| !name.is_empty()).unwrap_or(id);
            history.push(json!([edit.before,edit.after,kind,clip(label,320)]));
            let entry = ["target","geometry","layer","port","material","board"].into_iter()
                .find_map(|key| payload.get(key).filter(|row| row.is_object())).unwrap_or(&Value::Null);
            let object_id = if id.is_empty() {text(&entry["id"],"")} else {id};
            let timestamp = live.and_then(|record| record.public.as_ref())
                .and_then(|record| Project::output_timestamp(record.expires_at-RETENTION_SECONDS)).unwrap_or_default();
            let target_editor = archived.map(|record| &record["target_editor"]).or_else(|| {
                match live.and_then(|record| record.native_command.as_ref())
                {
                    Some(NativeCommand::TargetEditor {metadata,..}) => Some(metadata),
                    _ => None,
                }
            });
            let reason = target_editor.map_or("",|metadata| text(&metadata["reason"],""));
            let operation = target_editor.map_or("",|metadata| text(&metadata["operation"],""));
            let name = entry["name"].as_str().filter(|name| !name.is_empty())
                .or_else(|| names.get(object_id).map(String::as_str)).unwrap_or("");
            context.push(json!({"name":name,"target_id":object_id,"operation":operation,"timestamp":timestamp,"reason":reason}));
        }
        Ok((history,context,if target.is_some() {count} else {edits.len()}))
    }

    /// @brief 영수증에 남은 명령을 복원하고 직접 도체 이동은 당시 개정의 형상을 참조한다.
    fn evidence_native_command(&self, record: &ReceiptRecord) -> Result<Value>
    {
        let (kind, payload) = match &record.native_command
        {
            Some(NativeCommand::Design {forward,..} | NativeCommand::Parameter {forward,..} | NativeCommand::PcbFeatures {forward,..}
                | NativeCommand::Precision {forward,..} | NativeCommand::TargetEditor {forward,..}) => return Ok(forward.clone()),
            Some(NativeCommand::Metadata {kind,..}) => (kind.command(), Value::Null),
            Some(NativeCommand::Template {instance,..}) => (super::template::ARCHIVE_COMMAND, json!({"instance_id":instance})),
            Some(NativeCommand::PcbSelection) => ("pcb_stackup.apply", Value::Null),
            Some(NativeCommand::PcbImport {..}) => ("pcb.features.replace", Value::Null),
            Some(NativeCommand::PhysicalSetup {..}) => ("physical_setup.edit", Value::Null),
            Some(NativeCommand::NetworkImport {..} | NativeCommand::NetworkAssessment {..}) => ("network.library.replace", Value::Null),
            Some(NativeCommand::Measurement {..}) => ("measurement.workspace.replace", Value::Null),
            Some(NativeCommand::SweepSelection {..}) => ("sweep.selection.apply", Value::Null),
            Some(NativeCommand::DrawingAnnotations) => (super::ANNOTATION_COMMAND, Value::Null),
            None =>
            {
                let revision = self.read_revision(record.receipt.new_revision)?;
                let geometry = record.receipt.changed_ids.first().and_then(|id| {
                    rows(&revision["geometry"]).iter().find(|row| row["id"] == json!(id))
                });
                ("geometry.set",json!({"geometry":geometry}))
            }
        };
        Ok(json!({"type":kind,"payload":payload}))
    }
}

fn text<'a>(value: &'a Value, otherwise: &'a str) -> &'a str
{
    value.as_str().unwrap_or(otherwise)
}

fn clip(value: &str, limit: usize) -> String
{
    value.char_indices().nth(limit).map_or_else(|| value.to_owned(),|(offset,_)| format!("{} ... (표시 일부)",&value[..offset]))
}

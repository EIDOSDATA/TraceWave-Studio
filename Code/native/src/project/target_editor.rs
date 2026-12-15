//! @brief 공개 목표 편집의 조회, 명시 변경과 정착한 명령 영수증을 처리한다.

mod criterion_limits;
mod domain;
mod fields;
mod presets;
mod receipt;
mod sample_diagnostics;
mod values;
pub(super) use domain::solver_band;
pub(super) use receipt::{is_definition, verified_receipt};

use super::{Edit,EditTarget,NativeCommand,PendingEdit,Project,ReceiptRecord,RETENTION_SECONDS,
    check_cached_request,external_key};
use crate::{Error, Result, canonical_bytes, canonical_hash};
use serde_json::{Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

pub(crate) const PROFILE: &str = "rfad.target-editor/0.1";
pub(crate) const GET: &str = "target.editor.get";
pub(crate) const APPLY: &str = "target.editor.apply";
pub(crate) const RECEIPT: &str = "target.editor.receipt";
pub(crate) const READS: &[&str] = &[GET,RECEIPT];
pub(in crate::project) const SET: &str = "target.set";
pub(in crate::project) const REMOVE: &str = "target.remove";
const MAX_SAMPLES: usize = 1001;
const MAX_TARGETS: usize = 32;
const MAX_DTO_BYTES: usize = 60*1024;
pub(super) const FLAGS: &[&str] = &["revision","metrics","assessment","exports"];

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn exact(value: &Value, required: &[&str], optional: &[&str]) -> bool
{
    value.as_object().is_some_and(|fields| required.iter().all(|key| fields.contains_key(*key))
        && fields.keys().all(|key| required.contains(&key.as_str()) || optional.contains(&key.as_str())))
}

fn uuid(value: &Value, key: &str) -> Result<Uuid>
{
    value.as_str().and_then(|text| Uuid::parse_str(text).ok().filter(|id| id.to_string() == text))
        .ok_or_else(|| Error::at_path("E_SCHEMA","정규 UUID 문자열이 필요합니다.",key))
}

fn text<'a>(value: &'a Value, key: &str, limit: usize) -> Result<&'a str>
{
    value.as_str().filter(|text| !text.trim().is_empty() && text.chars().count() <= limit && !text.contains('\0'))
        .ok_or_else(|| Error::at_path("E_SCHEMA","설계 문자열이 유효하지 않습니다.",key))
}

fn selected(document: &Value, identity: &Value, preset: &Value) -> Result<Value>
{
    if identity.is_null()
    {
        if preset.is_null()
        {
            return Ok(fields::blank());
        }
        return presets::draft(preset);
    }
    if !preset.is_null()
    {
        return Err(Error::Conflict("대역 프리셋은 새 목표에 적용하십시오.").at_field("preset_id"));
    }
    uuid(identity,"target_id")?;
    rows(&document["targets"]).iter().find(|row| row["id"] == *identity).cloned()
        .ok_or(Error::Conflict("선택한 목표가 현재 프로젝트에 없습니다.").at_field("target_id"))
}

struct Apply<'a>
{
    revision: Uuid,
    command: Uuid,
    operation: &'a str,
    id: &'a Value,
    preset: &'a Value,
    values: &'a Value,
    reason: &'a str,
}

fn validate_input(input: &Value) -> Result<Apply<'_>>
{
    if !exact(input,&["expected_revision","command_id","operation","target_id","values","reason"],&["preset_id"])
    {
        return Err(Error::Schema("공개 목표 편집 요청의 필드가 다릅니다."));
    }
    let revision = uuid(&input["expected_revision"],"expected_revision")?;
    let command = uuid(&input["command_id"],"command_id")?;
    let operation = input["operation"].as_str().filter(|value| matches!(*value,"set" | "remove"))
        .ok_or(Error::Unsupported("목표 작업은 set 또는 remove여야 합니다.").at_field("operation"))?;
    let id = &input["target_id"];
    if !id.is_null()
    {
        uuid(id,"target_id")?;
    }
    let values = input["values"].as_object().ok_or(Error::Schema("변경 필드는 object여야 합니다.").at_field("values"))?;
    let reason = text(&input["reason"],"reason",512)?;
    let preset = &input["preset_id"];
    if operation == "remove" && (id.is_null() || !values.is_empty() || !preset.is_null())
    {
        return Err(Error::Schema("제거할 목표 ID와 빈 values가 필요합니다.").at_field("target_id"));
    }
    Ok(Apply {revision,command,operation,id,preset,values:&input["values"],reason})
}

/// @brief 명시 목표 명령과 편집 화면이 같은 목표 검증과 역명령을 사용한다.
pub(super) fn apply_definition(document: &mut Value, payload: &Value, set: bool, revision: Option<Uuid>) -> Result<(Vec<Uuid>,Value)>
{
    let kind = if set
    {
        SET
    }
    else
    {
        REMOVE
    };
    let change = domain::change(document,&json!({"type":kind,"payload":payload}),revision)?;
    *document = change.document;
    Ok((vec![change.id],change.inverse))
}

pub(in crate::project) fn replay(before: &Value, command: &Value, expected: &Value) -> Result<Value>
{
    domain::replay(before,command,expected)
}

pub(in crate::project) fn command_id(command: &Value) -> Result<Uuid>
{
    let payload = &command["payload"];
    let id = if command["type"] == SET
    {
        &payload["target"]["id"]
    }
    else
    {
        &payload["id"]
    };
    uuid(id,"target_id")
}

impl Project
{
    pub(crate) fn public_target_editor_read(&self, method: &str, input: &Value) -> Result<Value>
    {
        if method == RECEIPT
        {
            return self.target_editor_receipt(input);
        }
        if !exact(input,&["expected_revision","target_id"],&["preset_id"])
        {
            return Err(Error::Schema("공개 목표 조회의 필드가 다릅니다."));
        }
        let expected = uuid(&input["expected_revision"],"expected_revision")?;
        if expected != self.head()
        {
            return Err(Error::Conflict("목표 조회의 기준 개정이 현재 개정과 다릅니다.").at_field("expected_revision"));
        }
        let document = self.read_revision(expected)?;
        let result = self.target_editor_document(&document, expected, &input["target_id"], &input["preset_id"])?;
        if canonical_bytes(&result)?.len() > MAX_DTO_BYTES
        {
            return Err(Error::Resource("목표 편집 표시가 60 KiB 상한을 초과했습니다. 원본은 보존되며 출처/표본을 생략하지 않습니다.").at_field("target_id"));
        }
        Ok(result)
    }

    /// @brief 저장 개정의 목표·대역·표본과 출처를 데스크톱 화면에 제공한다.
    pub fn desktop_saved_target(&self, requested: Option<Uuid>) -> Result<Value>
    {
        let saved = self.saved_revision();
        let document = self.read_revision(saved)?;
        let targets = rows(&document["targets"]);
        let target = requested.and_then(|id| targets.iter().find(|item| item["id"] == json!(id))).or_else(|| targets.first());
        let identity = target.map_or(&Value::Null, |target| &target["id"]);
        let mut report = self.target_editor_document(&document, saved, identity, &Value::Null)?;
        if let Some(sampling) = target.and_then(|item| item.pointer("/band/sampling"))
            && let Some(samples) = sampling.get("frequencies")
        {
            report["desktop_sample_groups"] = fields::desktop_sample_groups(sampling);
            report["desktop_sample_states"] = Value::Array(rows(samples).iter()
                .map(|sample| sample["status"].clone()).collect());
        }
        if let Some(frequency) = target.and_then(|target| target.pointer("/observation/frequency"))
        {
            report["observation_frequency"] = frequency.clone();
        }
        Ok(report)
    }

    /// @brief 기존 목표와 독립된 직접 입력 또는 원문 프리셋 초안을 읽는다.
    pub fn desktop_target_draft(&self, preset: Option<&str>) -> Result<Value>
    {
        let saved = self.saved_revision();
        let document = self.read_revision(saved)?;
        self.target_editor_document(&document, saved, &Value::Null, &json!(preset))
    }

    /// @brief 같은 목표 원본과 표시 필드를 프로젝트 개정에 연결한다.
    fn target_editor_document(&self, document: &Value, expected: Uuid, identity: &Value, preset: &Value) -> Result<Value>
    {
        let target = selected(document, identity, preset)?;
        let items = rows(&document["targets"]).iter().map(|item| {
            Ok(json!({"id":item["id"],"label":item["name"],"summary":fields::summary(item)?}))
        }).collect::<Result<Vec<_>>>()?;
        Ok(json!({"profile":PROFILE,"project_id":self.id(),"revision_id":expected,"saved_revision":self.saved_revision(),
            "history":self.history_status(),"items":items,"selection":{"id":identity,"preset_id":preset,
                "fields":fields::fields_for(document,&target)?},"band_presets":presets::choices(),"input_status":fields::status(&target),
            "limits":{"max_targets":MAX_TARGETS,"max_samples_per_target":MAX_SAMPLES,"max_dto_bytes":MAX_DTO_BYTES},
            "evaluation_supported":false,"changes_solver_settings":false}))
    }

    /// @brief 원래 목표 편집 명령의 적용 여부를 현재 개정 및 ZIP의 보존 명령과 함께 읽는다.
    fn target_editor_receipt(&self, input: &Value) -> Result<Value>
    {
        if !exact(input,&["command_id"],&[])
        {
            return Err(Error::Schema("목표 영수증의 원래 필드가 다릅니다."));
        }
        let command = uuid(&input["command_id"],"command_id")?;
        let mut receipt = json!({"project_id":self.id(),"current_revision":self.head(),"command_id":command,"applied":false});
        if let Some(record) = self.edit_receipts().find(|record| record.command_id == command)
        {
            if let Some(NativeCommand::TargetEditor {metadata,..}) = &record.native_command
            {
                receipt["new_revision"] = json!(record.receipt.new_revision);
                receipt["applied"] = json!(true);
                copy_metadata(&mut receipt,metadata);
            }
        }
        else if self.archived_commands.contains(&command)
        {
            let archive = crate::archive::original_edit_commands(&self.root)?;
            if let Some(record) = archive.get(&command).filter(|record| record["project_id"] == json!(self.id()))
                && record["target_editor"]["profile"] == PROFILE
            {
                receipt["new_revision"] = record["new_revision"].clone();
                receipt["applied"] = json!(true);
                copy_metadata(&mut receipt,&record["target_editor"]);
            }
        }
        Ok(receipt)
    }

    /// @brief 입력 사유와 실제 목표 변경을 단일 기록자의 동일 영수증으로 게시한다.
    pub(crate) fn public_target_editor_apply(&mut self, epoch: Uuid, request_key: &str, digest: String, input: &Value, now: i64)
        -> Result<Value>
    {
        let request = validate_input(input)?;
        let key = external_key(epoch,request_key)?;
        self.reject_other_response_key(key,&digest,now)?;
        if let Some(record) = self.state.receipts.get(&key)
        {
            let public = record.public.as_ref().ok_or(Error::Conflict("이미 사용한 요청 키입니다."))?;
            check_cached_request(public.expires_at,&record.request_hash,&digest,now)?;
            return response(record);
        }
        if self.state.jobs.contains_key(&key)
        {
            return Err(Error::Conflict("같은 키가 다른 작업을 가리킵니다."));
        }
        self.check_epoch(epoch,now)?;
        self.commit_target_editor(request, key, digest, now)
    }

    /// @brief 화면에서 변경한 목표 필드를 공개 편집과 같은 검증 및 영수증 경로로 적용한다.
    pub fn apply_desktop_target_edit(&mut self, expected: Uuid, target: Uuid, command: Uuid, values: &Value, reason: &str)
        -> Result<Value>
    {
        let input = json!({"expected_revision":expected,"target_id":target,"command_id":command,
            "operation":"set","values":values,"reason":reason});
        self.apply_desktop_target_request(command, &input)
    }

    /// @brief 새 목표를 기존 영수증, 출처, 실행 취소 기록과 함께 한 번 게시한다.
    pub fn create_desktop_target(&mut self, expected: Uuid, command: Uuid, preset: Option<&str>, values: &Value, reason: &str)
        -> Result<Value>
    {
        let input = json!({"expected_revision":expected,"target_id":null,"command_id":command,
            "operation":"set","values":values,"reason":reason,"preset_id":preset});
        self.apply_desktop_target_request(command, &input)
    }

    /// @brief 선택한 목표를 제거하고 이전 원본과 역명령을 보존한다.
    pub fn remove_desktop_target(&mut self, expected: Uuid, target: Uuid, command: Uuid, reason: &str) -> Result<Value>
    {
        let input = json!({"expected_revision":expected,"target_id":target,"command_id":command,
            "operation":"remove","values":{},"reason":reason});
        self.apply_desktop_target_request(command, &input)
    }

    fn apply_desktop_target_request(&mut self, command: Uuid, input: &Value) -> Result<Value>
    {
        let request = validate_input(input)?;
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let digest = canonical_hash(&json!({"method":APPLY,"context":{"project_id":self.id()},"input":input}))?;
        self.reject_other_response_key(command, &digest, now)?;
        if let Some(record) = self.state.receipts.get(&command)
        {
            let public = record.public.as_ref().ok_or(Error::Conflict("이미 사용한 요청 키입니다."))?;
            check_cached_request(public.expires_at, &record.request_hash, &digest, now)?;
            return response(record);
        }
        if self.state.jobs.contains_key(&command)
        {
            return Err(Error::Conflict("같은 키가 다른 작업을 가리킵니다."));
        }
        self.commit_target_editor(request, command, digest, now)
    }

    fn commit_target_editor(&mut self, request: Apply<'_>, key: Uuid, digest: String, now: i64) -> Result<Value>
    {
        self.replay_or_check(key,request.command,request.revision,&digest)?;
        let before = self.read_revision(request.revision)?;
        let original = selected(&before,request.id,request.preset)?;
        let command = if request.operation == "remove"
        {
            json!({"type":REMOVE,"payload":{"id":request.id}})
        }
        else
        {
            let mut target = values::apply(&before,&original,request.values,request.reason)?;
            if !request.id.is_null() && target == original
            {
                return Err(Error::Conflict("원본을 변경하지 않는 입력입니다.").at_field("values"));
            }
            let id = if request.id.is_null()
            {
                Uuid::new_v4()
            }
            else
            {
                uuid(request.id,"target_id")?
            };
            target["id"] = json!(id);
            target.as_object_mut().ok_or(Error::Integrity("목표 저장 원본의 형식이 다릅니다."))?.remove("revision_id");
            target["source_refs"] = values::sources(&target["source_refs"],request.reason);
            json!({"type":SET,"payload":{"target":target}})
        };
        let change = domain::change(&before,&command,None)?;
        let revision_id = Uuid::new_v4();
        let flags = FLAGS.iter().map(|scope| (*scope).to_owned()).collect::<Vec<_>>();
        let metadata = json!({"profile":PROFILE,"target_id":change.id,"operation":request.operation,"reason":request.reason});
        let schema_migration = (before["schema_version"] != change.document["schema_version"]).then(||
            json!({"from":before["schema_version"],"to":change.document["schema_version"],"original_revision":request.revision}));
        let mut history = self.edit_history().clone();
        history.record(Edit {before:request.revision,after:revision_id,command_id:Some(request.command),target:EditTarget::Archive {
            changed_ids:vec![change.id],undo_changed_ids:None,undo_invalidation:flags.clone(),redo_invalidation:flags.clone()
        }});
        self.commit_edit(change.document,PendingEdit {request_key:key,request_hash:digest,command_id:request.command,revision_id,
            changed_ids:vec![change.id],invalidation_set:Some(flags),history_action:None,public_expires_at:Some(now+RETENTION_SECONDS),
            native_command:Some(NativeCommand::TargetEditor {forward:command,inverse:change.inverse,metadata,schema_migration}),
        },history)?;
        response(self.state.receipts.get(&key).ok_or(Error::Integrity("목표 편집의 적용 영수증이 없습니다."))?)
    }
}

fn copy_metadata(receipt: &mut Value, metadata: &Value)
{
    for key in ["profile","target_id","operation","reason"]
    {
        receipt[key] = metadata[key].clone();
    }
}

fn response(record: &ReceiptRecord) -> Result<Value>
{
    let (Some(NativeCommand::TargetEditor {metadata,schema_migration,..}),Some(public)) = (&record.native_command,&record.public)
    else
    {
        return Err(Error::Conflict("목표 편집에 사용한 원래 영수증이 아닙니다."));
    };
    let receipt = &record.receipt;
    let mut value = json!({"project_id":receipt.project_id,"new_revision":receipt.new_revision,"revision_hash":receipt.revision_hash,
        "changed_ids":receipt.changed_ids,"invalidation_set":receipt.invalidation_set,"history":public.history,
        "target_id":metadata["target_id"]});
    if let Some(migration) = schema_migration
    {
        value["schema_migration"] = migration.clone();
    }
    Ok(value)
}

//! @brief 공개 템플릿 적용과 보존 역명령을 한 원본 개정의 생성 사본으로 재구성한다.

use super::{ORIGIN_KEY, ORIGIN_SCHEMA, add_objects, key, review, rows};
use crate::project::{Edit, EditTarget, NativeCommand, PendingEdit, Project, editable_archive_hash, external_key};
use crate::{Error, MoveReceipt, Result, canonical_hash};
use serde_json::{Value, json};
use uuid::Uuid;

pub(crate) const COMMAND: &str = "template_instance.apply";
const INVALIDATION: &[&str] = &["revision","geometry","physics","network","metrics","assessment","exports"];

impl Project
{
    /// @brief 바뀌지 않은 본창 검토를 기존 편집 이력과 개정 기록자로 한 번 적용한다.
    pub fn apply_desktop_template(&mut self, command: Uuid, input: &Value) -> Result<MoveReceipt>
    {
        let expected = serde_json::from_value(input["expected_revision"].clone())?;
        let digest = canonical_hash(&json!({"method":"template.apply","project_id":self.id(),"input":input}))?;
        let edit = PendingEdit {request_key:command,request_hash:digest,command_id:command,revision_id:Uuid::new_v4(),
            changed_ids:Vec::new(),invalidation_set:None,history_action:None,native_command:None,public_expires_at:None};
        self.commit_template(edit,expected,input)
    }

    /// @brief 검토 해시를 다시 계산한 후 생성 객체와 출처 및 이력을 하나의 변경으로 저장한다.
    pub(in crate::project) fn commit_template(&mut self, mut edit: PendingEdit, expected: Uuid, input: &Value)
        -> Result<MoveReceipt>
    {
        if let Some(receipt) = self.replay_or_check(edit.request_key,edit.command_id,expected,&edit.request_hash)?
        {
            return Ok(receipt);
        }
        let instance: Uuid = serde_json::from_value(input["instance_id"].clone())?;
        let before = self.read_revision(expected)?;
        let prepared = review(&before,instance,input)?;
        let document = prepared.document.ok_or_else(|| Error::TemplateBlocked(prepared.response["issues"].clone()))?;
        if prepared.response["preview_hash"] != input["preview_hash"]
        {
            return Err(Error::Conflict("검토한 템플릿 후보와 입력이 다릅니다. 다시 미리 보십시오."));
        }
        let record = instance_record(&document,instance).ok_or(Error::Integrity("적용할 템플릿 출처가 없습니다."))?;
        let changed = changed_ids(&record["objects"])?;
        let invalidation: Vec<_> = INVALIDATION.iter().map(|scope| (*scope).to_owned()).collect();
        let mut history = self.edit_history().clone();
        history.record(Edit {before:expected,after:edit.revision_id,command_id:Some(edit.command_id),target:EditTarget::Archive {
            changed_ids:changed.clone(),undo_changed_ids:None,undo_invalidation:invalidation.clone(),redo_invalidation:invalidation.clone(),
        }});
        edit.changed_ids = changed;
        edit.invalidation_set = Some(invalidation);
        edit.native_command = Some(NativeCommand::Template {
            instance,
            preview_hash:input["preview_hash"].as_str().unwrap_or_default().to_owned(),
            schema_migration:schema_migration(&before,&document),
        });
        self.commit_edit(document,edit,history)
    }

    /// @brief 멱등 응답은 당시 검토와 개정의 정규 해시 및 적용 당시 이력을 반환한다.
    pub(crate) fn committed_template(&self, epoch: Uuid, key: &str) -> Result<Value>
    {
        let key = external_key(epoch,key)?;
        let record = self.state.receipts.get(&key).ok_or(Error::Integrity("템플릿 적용 영수증이 없습니다."))?;
        let Some(NativeCommand::Template {instance,preview_hash,schema_migration}) = &record.native_command else
        {
            return Err(Error::Conflict("다른 편집에 사용한 영수증입니다."));
        };
        let history = &record.public.as_ref().ok_or(Error::Integrity("템플릿 적용의 공개 이력 영수증이 없습니다."))?.history;
        let receipt = &record.receipt;
        let mut response = json!({"project_id":receipt.project_id,"new_revision":receipt.new_revision,
            "revision_hash":receipt.revision_hash,"changed_ids":receipt.changed_ids,"invalidation_set":receipt.invalidation_set,
            "history":history,"instance_id":instance,"preview_hash":preview_hash});
        if let Some(migration) = schema_migration
        {
            response["schema_migration"] = migration.clone();
        }
        Ok(response)
    }
}

fn changed_ids(objects: &Value) -> Result<Vec<Uuid>>
{
    let ids = super::object_ids(objects);
    Ok(["parameters","nets","geometry","ports"].into_iter().flat_map(|kind| rows(&ids[kind]))
        .map(|id| serde_json::from_value(id.clone())).collect::<std::result::Result<_,_>>()?)
}

/// @brief 최초 검토와 응답 유실 조회에 동일한 정규 해시 계약을 사용한다.
pub(super) fn preview_hash(project: &Value, expected: &Value, payload: &Value) -> Result<String>
{
    canonical_hash(&json!({"project_id": project, "expected_revision": expected, "payload": payload}))
}

/// @brief 현재 카드에 의존하지 않고 입력 개정과 적용 당시의 출처에서 명령 및 변경 대상을 검증한다.
pub(in crate::project) fn verify_receipt(before: &Value, after: &Value, instance: Uuid, review: &str,
    changes: &[Uuid]) -> Result<()>
{
    let record = instance_record(after, instance)
        .ok_or(Error::Integrity("템플릿 영수증에 대응하는 인스턴스가 접수 개정에 없습니다."))?;
    let payload = json!({"instance_id": instance, "expected_instance_hash": null, "replacement": record});
    if instance_record(before, instance).is_some() || record["base_revision"] != before["revision_id"]
        || record["base_content_hash"] != canonical_hash(before)?
        || preview_hash(&before["project_id"], &before["revision_id"], &payload)? != review
        || !record["objects"]["parameters"].is_object() || changed_ids(&record["objects"])? != changes
    {
        return Err(Error::Integrity("템플릿의 원래 입력, 검토 해시 또는 생성 객체와 영수증이 다릅니다."));
    }
    Ok(())
}

/// @brief ZIP 복원 시 원래 생성 객체만 이력의 변경 목록으로 되살린다.
pub(crate) fn archive_changed_ids(forward: &Value, inverse: &Value) -> Result<Vec<Uuid>>
{
    if forward["type"] != COMMAND || inverse["type"] != COMMAND
    {
        return Err(Error::Integrity("템플릿 원명령과 역명령의 종류가 다릅니다."));
    }
    let source = [forward,inverse].into_iter().map(|operation| &operation["payload"]["replacement"])
        .find(|record| record["objects"]["parameters"].is_object())
        .ok_or(Error::Integrity("템플릿 명령에 원래 생성 객체가 없습니다."))?;
    changed_ids(&source["objects"])
}

/// @brief 예전 원본으로 되돌려도 새 편집 개정에는 적용 당시의 문서 버전을 유지한다.
pub(in crate::project) fn history_schema(left: &Value, right: &Value) -> Option<Value>
{
    if left["schema_version"] == right["schema_version"]
    {
        return None;
    }
    let (before,after) = if left["schema_version"] == "rfad.project/0.6" {(right,left)} else {(left,right)};
    if after["schema_version"] != "rfad.project/0.6"
    {
        return None;
    }
    let id = rows(&after["extensions"][ORIGIN_KEY]["instances"]).iter().filter_map(|row| key(row).parse::<Uuid>().ok())
        .find(|&id| instance_record(before,id).is_none())?;
    archive_commands(before,after,id).ok()?;
    Some(after["schema_version"].clone())
}

fn schema_migration(before: &Value, after: &Value) -> Option<Value>
{
    (before["schema_version"] != after["schema_version"]).then(|| {
        json!({"from":before["schema_version"],"to":after["schema_version"],"original_revision":before["revision_id"]})
    })
}

fn instance_record(document: &Value, instance: Uuid) -> Option<&Value>
{
    let id = instance.to_string();
    rows(&document["extensions"][ORIGIN_KEY]["instances"]).iter().find(|row| key(row) == id)
}

/// @brief 현재 카드 조회 없이 보존 개정에서 최초 생성 사본과 정확한 제거 조건을 복원한다.
pub(crate) fn archive_commands(before: &Value, after: &Value, instance: Uuid) -> Result<(Value,Value)>
{
    let record = instance_record(after,instance).ok_or(Error::Integrity("보존할 템플릿 출처가 없습니다."))?;
    if instance_record(before,instance).is_some()
    {
        return Err(Error::Integrity("원래 개정에 같은 템플릿 인스턴스가 있습니다."));
    }
    let mut out = before.clone();
    let old_instances = rows(&out["extensions"][ORIGIN_KEY]["instances"]);
    let mut merged = old_instances.to_vec();
    merged.push(record.clone());
    merged.sort_by(|a,b| key(a).cmp(key(b)));
    out["extensions"][ORIGIN_KEY] = json!({"schema":ORIGIN_SCHEMA,"instances":merged});
    add_objects(&mut out,&record["objects"]).map_err(|_| Error::Integrity("템플릿 생성 객체의 보존 원본이 다릅니다."))?;
    out["schema_version"] = after["schema_version"].clone();
    let mut identity = record.as_object().ok_or(Error::Integrity("템플릿 출처의 구조가 다릅니다."))?.clone();
    let digest = identity.remove("record_hash");
    if editable_archive_hash(&out)? != editable_archive_hash(after)?
        || digest != Some(json!(canonical_hash(&Value::Object(identity))?))
    {
        return Err(Error::Integrity("템플릿 적용의 변경 또는 원래 출처 해시가 다릅니다."));
    }
    Ok((json!({"type":COMMAND,"payload":{"instance_id":instance,"expected_instance_hash":null,"replacement":record}}),
        json!({"type":COMMAND,"payload":{"instance_id":instance,"expected_instance_hash":digest,"replacement":null}})))
}

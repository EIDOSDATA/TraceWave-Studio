//! @brief 프로젝트 이름과 설명의 변경을 하나의 공개 명령과 보존 이력에 기록한다.

use super::{Edit, EditTarget, NativeCommand, PendingEdit, Project, editable_archive_hash, external_key};
use crate::{Error, MoveReceipt, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MetadataKind
{
    Set,
    Rename,
    Describe,
}

impl MetadataKind
{
    pub(crate) const COMMANDS: &[&str] = &["metadata.set", "metadata.rename", "metadata.describe"];

    pub(crate) fn parse(name: &str) -> Option<Self>
    {
        match name
        {
            "metadata.set" => Some(Self::Set),
            "metadata.rename" => Some(Self::Rename),
            "metadata.describe" => Some(Self::Describe),
            _ => None,
        }
    }

    pub(super) fn command(self) -> &'static str
    {
        match self
        {
            Self::Set => "metadata.set",
            Self::Rename => "metadata.rename",
            Self::Describe => "metadata.describe",
        }
    }

    fn keys(self) -> &'static [&'static str]
    {
        match self
        {
            Self::Set => &["name", "description"],
            Self::Rename => &["name"],
            Self::Describe => &["description"],
        }
    }
}

impl Project
{
    /// @brief 제목과 설명의 원래 문자열, 변경 범위와 개정을 원자적으로 게시한다.
    pub(super) fn commit_metadata(&mut self, mut edit: PendingEdit, expected: Uuid, kind: MetadataKind, payload: &Value)
        -> Result<MoveReceipt>
    {
        if let Some(receipt) = self.replay_or_check(edit.request_key, edit.command_id, expected, &edit.request_hash)?
        {
            return Ok(receipt);
        }
        let keys = kind.keys();
        if payload.as_object().is_none_or(|fields| fields.len() != keys.len() || keys.iter().any(|key| !fields.contains_key(*key)))
        {
            return Err(Error::Schema("프로젝트 메타데이터 명령의 본문 필드가 다릅니다.").at_field("command.payload"));
        }
        let mut document = self.read_revision(expected)?;
        for &key in keys
        {
            validate_text(&payload[key], key)?;
            document["metadata"][key] = payload[key].clone();
        }
        let schema = "rfad.project/0.6";
        let migration = (document["schema_version"] != schema).then(||
            json!({"from": document["schema_version"], "to": schema, "original_revision": expected}));
        document["schema_version"] = json!(schema);
        let invalidation = vec!["revision".to_owned(), "exports.metadata".to_owned()];
        let changed_ids = vec![self.id()];
        let mut history = self.edit_history().clone();
        history.record(Edit {
            before: expected, after: edit.revision_id, command_id: Some(edit.command_id),
            target: EditTarget::Archive {changed_ids: changed_ids.clone(),undo_changed_ids:None,
                undo_invalidation: invalidation.clone(), redo_invalidation: invalidation.clone()},
        });
        edit.changed_ids = changed_ids;
        edit.invalidation_set = Some(invalidation);
        edit.native_command = Some(NativeCommand::Metadata { kind, schema_migration: migration });
        self.commit_edit(document, edit, history)
    }

    /// @brief 요청 재전송에서도 최초 저장 형식 이관 정보를 그대로 제공한다.
    pub(crate) fn committed_metadata_migration(&self, epoch: Uuid, key: &str) -> Result<Option<Value>>
    {
        let key = external_key(epoch, key)?;
        let record = self.state.receipts.get(&key).ok_or(Error::Integrity("메타데이터 변경 영수증을 찾을 수 없습니다."))?;
        let Some(NativeCommand::Metadata {schema_migration, ..}) = &record.native_command
        else
        {
            return Err(Error::Integrity("메타데이터 변경 명령이 다른 영수증에 연결됐습니다."));
        };
        Ok(schema_migration.clone())
    }
}

fn validate_text(value: &Value, key: &str) -> Result<()>
{
    let (limit, field) = if key == "name" { (256, "command.payload.name") }
        else { (4096, "command.payload.description") };
    let value = value.as_str().filter(|text| text.chars().count() <= limit && (key == "description" || !text.trim().is_empty()))
        .ok_or_else(|| Error::Schema("문자열이 비어 있거나 길이 제한을 위반했습니다.").at_field(field))?;
    if value.len() > 4096 || value.contains('\0')
    {
        return Err(Error::Schema("문자열 크기 또는 NUL 문자 규칙을 위반했습니다.").at_field(field));
    }
    Ok(())
}

/// @brief 보존 ZIP의 원명령과 역명령으로 기존 공개 명령 본문을 되살린다.
pub(crate) fn metadata_archive_commands(before: &Value, after: &Value, kind: MetadataKind) -> Result<(Value, Value)>
{
    let mut projected = before.clone();
    for &key in kind.keys()
    {
        projected["metadata"][key] = after["metadata"][key].clone();
    }
    projected["schema_version"] = after["schema_version"].clone();
    if editable_archive_hash(&projected)? != editable_archive_hash(after)?
    {
        return Err(Error::Integrity("메타데이터 외의 값이 보존한 개정에서 변경됐습니다."));
    }
    let command = |document: &Value| {
        let payload: serde_json::Map<String, Value> = kind.keys().iter().map(|key| ((*key).to_owned(), document["metadata"][*key].clone())).collect();
        json!({"type": kind.command(), "payload": payload})
    };
    Ok((command(after), command(before)))
}

/// @brief 이관한 메타데이터의 실행 취소에서도 최신 문서 형식을 유지한다.
pub(super) fn metadata_history_schema(first: &Value, second: &Value) -> Option<Value>
{
    if first["schema_version"] == second["schema_version"]
    {
        return None;
    }
    let (before, after) = if first["schema_version"] == "rfad.project/0.6" { (second, first) } else { (first, second) };
    if after["schema_version"] != "rfad.project/0.6"
    {
        return None;
    }
    metadata_archive_commands(before, after, MetadataKind::Set).ok()?;
    Some(after["schema_version"].clone())
}

//! @brief 실행 요청을 다시 보내지 않고 하나의 기록자 상태에서 편집 영수증과 개정을 확인한다.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Deserialize;
use serde_json::Value;
use crate::project::target_editor;
use uuid::Uuid;

use super::super::{DesktopProjectHeader, NativeCommand, ReceiptRecord, STATE_FILE, read_bounded};
use crate::{Error, Result, canonical_hash};

mod measurement;
mod request;

pub use request::DesktopRequestSource;

#[cfg(test)]
mod tests;

/// @brief 검증한 명령에 맞는 상세 정보만 읽기 전용 표로 전달한다.
enum Detail
{
    Measurement(Value),
    Target(Value),
}

/// @brief 접수한 편집 영수증을 검증한 결과다.
pub struct DesktopRecoveredEdit
{
    pub revision: Uuid,
    pub parents: Vec<Uuid>,
    pub revision_hash: String,
    pub file_hash: String,
    pub changes: usize,
    pub template_instance: Option<Uuid>,
}

/// @brief 같은 상태 파일에서 읽은 저장 개정, 최신 개정과 해당 명령의 영수증이다.
pub struct DesktopEditAuthority
{
    pub project: Uuid,
    pub command: Uuid,
    pub saved: Uuid,
    pub head: Uuid,
    pub receipt: Option<DesktopRecoveredEdit>,
}

#[derive(Deserialize)]
struct Journal
{
    receipts: BTreeMap<Uuid,ReceiptRecord>,
    #[serde(default)]
    quarantined_revisions: BTreeSet<Uuid>,
}

impl DesktopEditAuthority
{
    /// @brief 단일 상태 사본의 현재·저장 개정과 영수증에 등록된 개정 원본을 검증한다.
    pub fn read(path: &Path, command: Uuid) -> Result<Self>
    {
        let raw = read_bounded(&path.join(STATE_FILE))?;
        let header = DesktopProjectHeader::parse(&raw)?;
        let journal: Journal = serde_json::from_slice(&raw)?;
        Self::from_journal(path, command, &header, journal).map(|(authority, _)| authority)
    }

    /// @brief 대조 도중 상태 파일을 다시 읽지 않고 최초로 읽은 한 기록에서 편집을 검증한다.
    fn from_journal(path: &Path, command: Uuid, header: &DesktopProjectHeader, journal: Journal)
        -> Result<(Self, Option<Detail>)>
    {
        header.read_document(path,header.saved)?;
        if header.saved != header.head
        {
            header.read_document(path,header.head)?;
        }
        let mut matches = journal.receipts.into_values().filter(|entry| entry.command_id == command);
        let mut detail = None;
        let receipt = matches.next().map(|entry|
        {
            let receipt = entry.receipt;
            let revision = receipt.new_revision;
            if matches.next().is_some() || receipt.project_id != header.project_id
                || journal.quarantined_revisions.contains(&revision)
            {
                return Err(Error::Integrity("명령 영수증과 프로젝트의 등록 개정이 일치하지 않습니다."));
            }
            let document = header.read_document(path,revision)?;
            if canonical_hash(&document)? != receipt.revision_hash
            {
                return Err(Error::Integrity("영수증의 정규 개정 해시가 다릅니다."));
            }
            let file_hash = header.revisions[&revision].sha256.clone();
            let parents: Vec<Uuid> = serde_json::from_value(document["parent_revision_ids"].clone())?;
            let [parent] = parents.as_slice() else
            {
                return Err(Error::Integrity("편집 영수증의 입력 개정이 하나로 고정되지 않았습니다."));
            };
            if *parent == revision || journal.quarantined_revisions.contains(parent)
            {
                return Err(Error::Integrity("편집 영수증의 입력 개정을 확인할 수 없습니다."));
            }
            let before = header.read_document(path, *parent)?;
            match &entry.native_command
            {
                Some(NativeCommand::Measurement { metadata, .. }) =>
                {
                    let scopes = receipt.invalidation_set.as_deref().unwrap_or_default();
                    let checked = measurement::applied(&before, &document, metadata, &receipt.changed_ids, scopes)?;
                    detail = Some(Detail::Measurement(checked));
                }
                Some(NativeCommand::TargetEditor { forward, inverse, metadata, .. }) =>
                {
                    detail = Some(Detail::Target(target_editor::verified_receipt(
                        &before, &document, forward, inverse, Some(metadata), &receipt.changed_ids,
                    )?));
                }
                Some(NativeCommand::Design { forward, inverse, .. })
                    if target_editor::is_definition(forward) || target_editor::is_definition(inverse) =>
                {
                    detail = Some(Detail::Target(target_editor::verified_receipt(
                        &before, &document, forward, inverse, None, &receipt.changed_ids,
                    )?));
                }
                _ => {}
            }
            let template_instance = if let Some(NativeCommand::Template { instance, preview_hash, .. }) = entry.native_command
            {
                crate::project::template::verify_receipt(&before, &document, instance, &preview_hash, &receipt.changed_ids)?;
                Some(instance)
            }
            else
            {
                None
            };
            Ok(DesktopRecoveredEdit {revision, parents, revision_hash:receipt.revision_hash, file_hash,
                changes:receipt.changed_ids.len(), template_instance})
        }).transpose()?;
        Ok((Self {project:header.project_id, command, saved:header.saved, head:header.head, receipt}, detail))
    }
}

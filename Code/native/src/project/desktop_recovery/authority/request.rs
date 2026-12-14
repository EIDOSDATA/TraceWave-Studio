//! @brief 재접수 없이 편집·작업·발행·측정 첨부·연구·PCB 원문 전송·RF 캠페인의 영수증을 조회한다.

use super::{DesktopEditAuthority, DesktopProjectHeader, Detail, Error, Journal, Path, Result, STATE_FILE, Uuid, read_bounded};
use crate::project::{DesktopRecoveryPreview, Project, State, external_key};
use serde_json::{Value, json};
use std::sync::Arc;

mod attachment;
mod original;
mod pcb;
mod records;
mod rf;
mod selection;
mod study;

#[cfg(test)]
mod tests;

/// @brief 공개 요청 키의 해시를 작업 ID나 편집 명령 UUID로 해석하지 않는다.
#[derive(Clone, Copy)]
enum Query
{
    Id(Uuid),
    Key(Uuid),
}

/// @brief 한 종류로 식별한 요청만 영수증 대조를 진행한다.
enum Request
{
    Edit(Uuid),
    Job(Uuid),
    Cancellation(Uuid),
    Selection(Uuid),
    Publication(Uuid),
    Attachment(Uuid),
    Study(Uuid, Option<Uuid>),
    Pcb(Uuid, Option<Uuid>),
    Rf(Uuid, Option<Uuid>),
}

/// @brief 기록자 잠금과 작업자는 넘기지 않고 조회할 사본의 경로와 프로젝트 ID만 함께 보관한다.
#[derive(Clone)]
pub struct DesktopRequestSource
{
    path: Arc<Path>,
    project: Uuid,
}

impl Project
{
    /// @brief 편집 중인 사본을 다시 열지 않고 백그라운드에서 영수증을 확인할 수 있게 한다.
    pub fn desktop_request_source(&self) -> DesktopRequestSource
    {
        DesktopRequestSource { path: Arc::from(self.root.as_path()), project: self.id() }
    }
}

impl DesktopRecoveryPreview
{
    /// @brief 복구 후보를 확인한 프로젝트의 ID를 이후 조회의 소유자 기준으로 고정한다.
    pub fn desktop_request_source(&self, path: &Path) -> DesktopRequestSource
    {
        DesktopRequestSource { path: Arc::from(path), project: self.project }
    }

    /// @brief 명령·작업·발행·측정 첨부·연구·PCB 전송·RF 캠페인 ID로 현재 기록을 조회한다.
    pub fn lookup_request_id(&self, path: &Path, id: Uuid) -> Result<Value>
    {
        self.desktop_request_source(path).lookup_request_id(id)
    }

    /// @brief 응답에서 ID를 받지 못한 경우 원래 발급 구간과 요청 키를 그대로 결합해 이력만 조회한다.
    pub fn lookup_request_key(&self, path: &Path, epoch: Uuid, key: &str) -> Result<Value>
    {
        self.desktop_request_source(path).lookup_request_key(epoch, key)
    }
}

impl DesktopRequestSource
{
    /// @brief 조회 대상으로 고정한 프로젝트 사본의 경로를 돌려준다.
    pub fn path(&self) -> &Path
    {
        &self.path
    }

    /// @brief 명령·작업·발행·측정 첨부·연구·PCB 전송·RF 캠페인 ID에 해당하는 마지막 영속 기록만 확인한다.
    pub fn lookup_request_id(&self, id: Uuid) -> Result<Value>
    {
        self.request_report(Query::Id(id))
    }

    /// @brief 원래 발급 구간과 공백까지 보존한 요청 키로 접수 기록을 확인한다.
    pub fn lookup_request_key(&self, epoch: Uuid, key: &str) -> Result<Value>
    {
        if !(1..=128).contains(&key.chars().count()) || key.chars().any(|ch| ch < ' ')
        {
            return Err(Error::Schema("원래 요청 키는 제어 문자가 없는 1~128자여야 합니다."));
        }
        self.request_report(Query::Key(external_key(epoch, key)?))
    }

    /// @brief 한 번 읽은 상태에서 프로젝트 소유자와 입력 개정을 대조한다. 원래 요청 키는 반환하지 않는다.
    fn request_report(&self, query: Query) -> Result<Value>
    {
        let path = self.path();
        let raw = read_bounded(&path.join(STATE_FILE))?;
        let header = DesktopProjectHeader::parse(&raw)?;
        if self.project != header.project_id
        {
            return Err(Error::Conflict("선택한 프로젝트가 달라졌습니다. 조회할 프로젝트를 다시 확인하십시오."));
        }
        let state: State = serde_json::from_slice(&raw)?;
        if [header.head, header.saved].iter().any(|id| state.quarantined_revisions.contains(id))
        {
            return Err(Error::Integrity("격리된 개정은 영수증 조회의 기준으로 사용할 수 없습니다."));
        }
        let request = query.resolve(&state)?;
        if !matches!(request, Some(Request::Edit(_)))
        {
            header.read_document(path, header.saved)?;
            if header.head != header.saved
            {
                header.read_document(path, header.head)?;
            }
        }
        let receipt = match request
        {
            Some(Request::Edit(id)) =>
            {
                let journal = Journal { receipts: state.receipts, quarantined_revisions: state.quarantined_revisions };
                let (authority, detail) = DesktopEditAuthority::from_journal(path, id, &header, journal)?;
                let edit = authority.receipt
                    .ok_or(Error::Integrity("해당 명령의 편집 영수증을 확인할 수 없습니다."))?;
                let mut receipt = json!({
                    "kind": "edit", "id": id, "input": edit.parents[0], "revision": edit.revision,
                    "canonical": edit.revision_hash, "sha256": edit.file_hash,
                    "changes": edit.changes, "instance": edit.template_instance,
                });
                match detail
                {
                    Some(Detail::Measurement(data)) => receipt["measurement"] = data,
                    Some(Detail::Target(data)) => receipt["target"] = data,
                    None => {}
                }
                receipt
            }
            Some(Request::Job(id)) => records::job(path, &header, &state, id)?,
            Some(Request::Cancellation(key)) => records::cancellation(path, &header, &state, key)?,
            Some(Request::Selection(key)) => selection::report(path, &header, &state, key)?,
            Some(Request::Publication(id)) => records::publication(path, &header, &state, id)?,
            Some(Request::Attachment(id)) => attachment::report(path, &header, &state, id)?,
            Some(Request::Study(id, key)) => study::report(path, &header, &state, id, key)?,
            Some(Request::Pcb(id, key)) => pcb::report(path, &header, &state, id, key)?,
            Some(Request::Rf(id, key)) => rf::report(path, &header, &state, id, key)?,
            None => Value::Null,
        };
        let identity = match query
        {
            Query::Id(id) => json!(id),
            Query::Key(_) => receipt["id"].clone(),
        };
        Ok(json!({"project": header.project_id, "saved": header.saved, "head": header.head,
            "identity": identity, "receipt": receipt}))
    }
}

impl Query
{
    /// @brief 저장 키와 응답의 소유 ID를 구분하고 중복된 결과에서 임의의 한 건을 고르지 않는다.
    fn resolve(self, state: &State) -> Result<Option<Request>>
    {
        let mut found = Vec::new();
        match self
        {
            Self::Id(id) =>
            {
                if state.receipts.values().any(|entry| entry.command_id == id)
                {
                    found.push(Request::Edit(id));
                }
                if state.jobs.values().any(|job| job.id == id)
                {
                    found.push(Request::Job(id));
                }
                if state.publications.contains_key(&id)
                {
                    found.push(Request::Publication(id));
                }
                if attachment::registered(state, id)
                {
                    found.push(Request::Attachment(id));
                }
                if study::registered(state, id)
                {
                    found.push(Request::Study(id, None));
                }
                if pcb::registered(state, id)
                {
                    found.push(Request::Pcb(id, None));
                }
                if rf::registered(state, id)
                {
                    found.push(Request::Rf(id, None));
                }
            }
            Self::Key(key) =>
            {
                if let Some(entry) = state.measurement_receipts.get(&key)
                {
                    found.push(Request::Attachment(attachment::receipt_id(&entry.response)?));
                }
                if let Some(entry) = state.study_receipts.get(&key)
                {
                    found.push(Request::Study(study::identity(&entry.response["study_id"])?, Some(key)));
                }
                if let Some(entry) = state.pcb_import_receipts.get(&key)
                {
                    found.push(Request::Pcb(pcb::identity(&entry.response["upload_id"])?, Some(key)));
                }
                if let Some(entry) = state.rf_validation_receipts.get(&key)
                {
                    found.push(Request::Rf(original::identity(&entry.response["validation_id"])?, Some(key)));
                }
                if let Some(edit) = state.receipts.get(&key).filter(|entry| entry.public.is_some())
                {
                    found.push(Request::Edit(edit.command_id));
                }
                if let Some(job) = state.jobs.get(&key)
                {
                    found.push(Request::Job(job.id));
                }
                if state.cancellations.contains_key(&key)
                {
                    found.push(Request::Cancellation(key));
                }
                if state.selection_receipts.contains_key(&key)
                {
                    found.push(Request::Selection(key));
                }
                if let Some(entry) = state.archive_receipts.get(&key)
                {
                    let package = serde_json::from_value(entry.response["package_id"].clone())
                        .map_err(|_| Error::Integrity("발행 영수증의 묶음 ID가 없습니다."))?;
                    found.push(Request::Publication(package));
                }
            }
        }
        if found.len() > 1
        {
            return Err(Error::Integrity("한 식별자에 여러 종류의 영수증이 있습니다."));
        }
        Ok(found.pop())
    }
}

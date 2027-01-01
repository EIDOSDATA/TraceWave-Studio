//! @brief 작업 영역의 새 프로젝트 생성, 작업 상태와 장애 복구를 관리한다.

use crate::archive::{Receiver, publish_project_folder, validate_path};
use crate::jobs::{Job, MAX_JOBS, MAX_QUEUE, Operation};
use crate::project::{MAX_RECEIPTS, RETENTION_SECONDS, ResponseReceipt, check_cached_request, external_key,
    read_limited, write_atomic_state};
use crate::{Error, LengthDisplayUnit, Project, Result, canonical_bytes};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use unicode_casefold::UnicodeCaseFold;
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

#[cfg(test)]
mod tests;

const STATE_FILE: &str = "workspace-jobs.json";
const MAX_PROJECTS: usize = 32;

#[derive(Clone, Default, Deserialize, Serialize)]
struct WorkspaceState
{
    jobs: BTreeMap<Uuid, Job>,
    cancellations: BTreeMap<Uuid, ResponseReceipt>,
}

/// @brief 작업 영역 요청 키를 쓰는 빈 프로젝트 생성 작업의 입력이다.
pub(crate) struct CreationRequest<'a>
{
    pub epoch: Uuid,
    pub key: &'a str,
    pub digest: String,
    pub path: &'a str,
    pub name: &'a str,
    pub summary: bool,
}

/// @brief 원본 수신과 프로젝트 생성의 작업 영역 기록자다.
pub(crate) struct Workspace
{
    pub receiver: Receiver,
    state: WorkspaceState,
}

impl Workspace
{
    pub fn open(path: &Path) -> Result<Self>
    {
        let receiver = Receiver::open(path)?;
        let state = match read_limited(&receiver.storage().join(STATE_FILE), 24 * 1024 * 1024)
        {
            Ok(raw) => serde_json::from_slice(&raw)?,
            Err(Error::Io(error)) if error.kind() == ErrorKind::NotFound => WorkspaceState::default(),
            Err(error) => return Err(error),
        };
        Ok(Self {receiver, state})
    }

    pub fn has_request(&self, key: Uuid) -> bool
    {
        self.receiver.has_request(key) || self.has_local_request(key)
    }

    pub fn has_local_request(&self, key: Uuid) -> bool
    {
        self.state.jobs.contains_key(&key) || self.state.cancellations.contains_key(&key)
    }

    pub fn has_job(&self, id: Uuid) -> bool
    {
        self.state.jobs.values().any(|job| job.id == id)
    }

    /// @brief 원래 프로젝트를 읽기 전용으로 사용해 임시 사본과 접수 응답을 함께 게시한다.
    pub fn apply_sweep_selection(&self, source: &Project, data: &Value, epoch: Uuid, key: &str, digest: String, now: i64)
        -> Result<Value>
    {
        let request = external_key(epoch,key)?;
        let projects = self.receiver.projects()?;
        if let Some(receipt) = projects.iter().find_map(|(_,_,project)| project.selection_receipts.get(&request))
        {
            if receipt.source_project != source.id()
            {
                return Err(Error::Conflict("이 후보 채택 영수증은 다른 원본 프로젝트에 속합니다."));
            }
            check_cached_request(receipt.delivery.expires_at,&receipt.delivery.digest,&digest,now)?;
            return Ok(receipt.delivery.response.clone());
        }
        self.check_key(request,epoch,now)?;
        let path = data["path"].as_str().ok_or(Error::Schema("새 편집 사본의 경로가 필요합니다."))?;
        let slug = project_slug(path)?;
        let command: Uuid = serde_json::from_value(data["command_id"].clone())?;
        let copy = Uuid::new_v5(&command,b"sweep-selection-project");
        if projects.iter().any(|(_,_,project)| project.project_id == copy)
        {
            return Err(Error::Conflict("같은 명령으로 생성한 사본이 이미 있습니다. 접수 영수증을 확인하십시오."));
        }
        let folder = self.receiver.project_folder()?;
        if self.receiver.has_reserved_path(path) || existing_alias(&folder,slug)?.is_some()
        {
            return Err(Error::Conflict("기존 프로젝트나 복원 예약 경로가 이미 있습니다."));
        }
        if projects.len() >= MAX_PROJECTS
        {
            return Err(Error::Resource("작업 영역의 프로젝트 수가 32개에 도달했습니다."));
        }
        let staging = tempfile::Builder::new().prefix(".tracewave-selection-").tempdir_in(&folder)?;
        let staged = staging.path().join(slug);
        let response = source.stage_sweep_selection(&staged,data,command,request,digest,now)?;
        publish_project_folder(&staged,&folder.join(slug))?;
        Ok(response)
    }

    /// @brief 새 사본의 접수를 확인하며 영수증이 없을 때에는 생성 여부를 단정하지 않는다.
    pub fn sweep_selection_receipt(&self, source: Uuid, epoch: Uuid, key: &str, now: i64) -> Result<Value>
    {
        let request = external_key(epoch,key)?;
        let projects = self.receiver.projects()?;
        if !projects.iter().any(|(_,_,project)| project.project_id == source)
        {
            return Err(Error::Conflict("접수 영수증의 원본 프로젝트가 작업 영역에 없습니다."));
        }
        let receipt = projects.iter().find_map(|(_,_,project)| project.selection_receipts.get(&request));
        if let Some(receipt) = receipt
        {
            if receipt.source_project != source
            {
                return Err(Error::Conflict("이 후보 채택 영수증은 다른 원본 프로젝트에 속합니다."));
            }
            if receipt.delivery.expires_at > now
            {
                return Ok(json!({"status":"found","authoritative":true,"response":receipt.delivery.response,
                    "reason":"보존된 원자 접수 영수증을 확인했습니다."}));
            }
        }
        else if self.has_request(request) || projects.iter().any(|(_,_,project)| project.requests.contains(&request))
        {
            return Err(Error::Conflict("같은 요청 키가 후보 채택 이외의 기능에 사용됐습니다."));
        }
        let active = self.receiver.epoch(now).is_some_and(|active| active.id == epoch);
        let status = if receipt.is_none() && active {"unresolved"} else {"expired"};
        Ok(json!({"status":status,"authoritative":true,"response":null,
            "reason":"생성 여부를 확정할 보존 영수증이 없습니다. 원 작업 확인 전 새 요청 키로 다시 생성하지 마십시오."}))
    }

    pub fn admit_creation(&mut self, request: CreationRequest<'_>, now: i64) -> Result<Value>
    {
        let key = external_key(request.epoch, request.key)?;
        if let Some(job) = self.state.jobs.get(&key)
        {
            check_cached_request(job.expires_at, &job.request_digest, &request.digest, now)?;
            return Ok(job.ack());
        }
        self.check_key(key, request.epoch, now)?;
        project_slug(request.path)?;
        validate_project_name(request.name)?;
        if self.state.jobs.len() >= MAX_JOBS || self.receipt_count() >= MAX_RECEIPTS
            || self.state.jobs.values().filter(|job| job.state() == "queued").count() >= MAX_QUEUE
        {
            return Err(Error::Resource("프로젝트 생성 작업의 보존 또는 대기열 상한에 도달했습니다."));
        }
        let initial = initial_document(request.name, now)?;
        let operation = Operation::Create {path:request.path.to_owned(), initial, summary:request.summary};
        let job = Job::accept(request.digest, None, operation, now);
        let reply = job.ack();
        let mut state = self.state.clone();
        state.jobs.insert(key, job);
        self.persist(state)?;
        Ok(reply)
    }

    pub fn job_status(&self, id: Uuid, cursor: usize) -> Result<Value>
    {
        self.state.jobs.values().find(|job| job.id == id).and_then(|job| job.status(cursor))
            .ok_or(Error::Schema("작업 영역의 작업 또는 cursor를 찾을 수 없습니다."))
    }

    pub fn cancel_job(&mut self, epoch: Uuid, key: &str, digest: String, id: Uuid, reason: &str, now: i64) -> Result<Value>
    {
        let key = external_key(epoch, key)?;
        if let Some(receipt) = self.state.cancellations.get(&key)
        {
            check_cached_request(receipt.expires_at, &receipt.digest, &digest, now)?;
            return Ok(receipt.response.clone());
        }
        self.check_key(key, epoch, now)?;
        if self.receipt_count() >= MAX_RECEIPTS
        {
            return Err(Error::Resource("작업 영역의 취소 영수증 보존 상한에 도달했습니다."));
        }
        let mut state = self.state.clone();
        let job = state.jobs.values_mut().find(|job| job.id == id).ok_or(Error::Schema("취소할 생성 작업이 없습니다."))?;
        let response = job.cancel_queued(reason, now);
        state.cancellations.insert(key, ResponseReceipt {digest, expires_at:now + RETENTION_SECONDS, response:response.clone()});
        self.persist(state)?;
        Ok(response)
    }

    /// @brief 접수한 최초 원본을 그대로 생성하며 폴더 게시 뒤의 재시작도 복구한다.
    pub fn run_pending(&mut self, now: i64) -> Result<()>
    {
        while let Some((key, job)) = self.state.jobs.iter()
            .filter(|(_, job)| matches!(job.state(), "queued" | "running")).min_by_key(|(_, job)| job.accepted_at)
        {
            let key = *key;
            let job = job.clone();
            let recovering = job.state() == "running";
            if !recovering
            {
                let mut state = self.state.clone();
                state.jobs.get_mut(&key).expect("접수한 생성 작업이 필요합니다.").add_event("running", now, None);
                self.persist(state)?;
            }
            let result = self.create(&job, recovering);
            let mut state = self.state.clone();
            let job = state.jobs.get_mut(&key).expect("접수한 생성 작업이 필요합니다.");
            match result
            {
                Ok(result) => job.add_event("completed", now, Some(("operation_result", result))),
                Err(error) => job.add_event("failed", now, Some(("error", json!({
                    "code":error.to_string().split_whitespace().next().unwrap_or("E_DISK"),"message_ko":error.to_string(),
                })))),
            }
            self.persist(state)?;
        }
        Ok(())
    }

    fn create(&self, job: &Job, recovering: bool) -> Result<Value>
    {
        let Operation::Create { path, initial, summary } = &job.operation else
        {
            return Err(Error::Integrity("작업 영역에 다른 종류의 작업을 등록했습니다."));
        };
        let slug = project_slug(path)?;
        let revision: Uuid = serde_json::from_value(initial["revision_id"].clone())?;
        let identity: Uuid = serde_json::from_value(initial["project_id"].clone())?;
        if self.receiver.has_reserved_path(path)
        {
            return Err(Error::Conflict("복원한 프로젝트가 사용하는 경로입니다."));
        }
        let folder = self.receiver.project_folder()?;
        let target = folder.join(slug);
        match existing_alias(&folder, slug)?
        {
            Some(existing) if recovering && existing == target =>
            {
                if !fs::symlink_metadata(&existing)?.file_type().is_dir() || existing.canonicalize()? != existing
                {
                    return Err(Error::Conflict("재개할 경로는 원래 프로젝트 폴더여야 합니다."));
                }
                let project = Project::open(&existing)?;
                if project.id() != identity || project.read_revision(revision)? != *initial
                {
                    return Err(Error::Conflict("이미 있는 프로젝트가 접수한 최초 원본과 다릅니다."));
                }
                return project.open_revision_result(revision, revision, *summary);
            }
            Some(_) => return Err(Error::Conflict("기존 프로젝트 경로를 덮어쓸 수 없습니다.")),
            None => (),
        }
        if self.receiver.projects()?.len() >= MAX_PROJECTS
        {
            return Err(Error::Resource("작업 영역의 프로젝트 수가 32개에 도달했습니다."));
        }
        publish_initial_project(&target, initial, |project| project.open_revision_result(revision, revision, *summary))
    }

    fn check_key(&self, key: Uuid, epoch: Uuid, now: i64) -> Result<()>
    {
        if self.has_request(key) || self.receiver.projects()?.iter().any(|(_, _, project)| project.requests.contains(&key))
        {
            return Err(Error::Conflict("같은 작업 영역 요청 키가 다른 기능에 사용됐습니다."));
        }
        if !self.receiver.epoch(now).is_some_and(|active| active.id == epoch)
        {
            return Err(Error::IdempotencyExpired("작업 영역에서 발급한 epoch가 필요합니다."));
        }
        Ok(())
    }

    fn receipt_count(&self) -> usize
    {
        self.state.jobs.len() + self.state.cancellations.len()
    }

    fn persist(&mut self, state: WorkspaceState) -> Result<()>
    {
        write_atomic_state(self.receiver.storage(), STATE_FILE, &state)?;
        self.state = state;
        Ok(())
    }
}

impl Project
{
    /// @brief 새 프로젝트의 미리보기와 저장에서 같은 규칙으로 하위 폴더 이름 하나만 허용한다.
    pub fn validate_desktop_folder_name(folder: &str) -> Result<()>
    {
        if folder.contains('/') || validate_path(folder).is_err()
        {
            return Err(Error::Schema("새 프로젝트 폴더 이름을 확인하십시오."));
        }
        Ok(())
    }

    /// @brief 선택한 폴더 아래에 빈 설계의 첫 저장 개정을 원자적으로 게시한다.
    pub fn create_desktop_blank(parent: &Path, folder: &str, name: &str, unit: LengthDisplayUnit) -> Result<PathBuf>
    {
        validate_project_name(name)?;
        Self::validate_desktop_folder_name(folder)?;
        let parent = parent.canonicalize()?;
        if existing_alias(&parent, folder)?.is_some()
        {
            return Err(Error::Conflict("기존 프로젝트 경로를 덮어쓸 수 없습니다."));
        }
        let target = parent.join(folder);
        let mut initial = initial_document(name, OffsetDateTime::now_utc().unix_timestamp())?;
        unit.write_preference(&mut initial);
        publish_initial_project(&target, &initial, |_| Ok(()))?;
        Ok(target)
    }
}

/// @brief 공개 생성 작업과 데스크톱 폴더 생성은 준비된 프로젝트만 목적지에 게시한다.
fn publish_initial_project<T>(target: &Path, initial: &Value, prepare: impl FnOnce(&Project) -> Result<T>) -> Result<T>
{
    let folder = target.parent().ok_or(Error::Schema("새 프로젝트의 상위 폴더가 필요합니다."))?;
    let staging = tempfile::Builder::new().prefix(".tracewave-create-").tempdir_in(folder)?;
    let source = staging.path().join("project");
    let project = Project::create(&source, initial)?;
    let result = prepare(&project)?;
    drop(project);
    publish_project_folder(&source, target)?;
    Ok(result)
}

fn validate_project_name(name: &str) -> Result<()>
{
    if name.trim().is_empty() || name.chars().count() > 256 || name.len() > 4096 || name.contains('\0')
    {
        return Err(Error::Schema("새 프로젝트의 이름은 UTF-8 원문으로 1~256자여야 합니다."));
    }
    Ok(())
}

fn project_slug(path: &str) -> Result<&str>
{
    validate_path(path)?;
    path.strip_prefix("projects/").filter(|name| !name.contains('/') && path.chars().count() <= 256)
        .ok_or(Error::Schema("새 프로젝트는 projects/이름 형식의 경로가 필요합니다."))
}

fn existing_alias(folder: &Path, slug: &str) -> Result<Option<PathBuf>>
{
    let normalized: String = slug.nfc().case_fold().collect();
    for entry in fs::read_dir(folder)?
    {
        let entry = entry?;
        if entry.file_name().to_str().is_some_and(|name| name.nfc().case_fold().collect::<String>() == normalized)
        {
            return Ok(Some(entry.path()));
        }
    }
    Ok(None)
}

fn initial_document(name: &str, now: i64) -> Result<Value>
{
    let timestamp = OffsetDateTime::from_unix_timestamp(now).ok().and_then(|time| time.format(&Rfc3339).ok())
        .ok_or(Error::Schema("새 프로젝트의 UTC 생성 시각을 기록할 수 없습니다."))?;
    let world = Uuid::new_v4();
    let frame = |id: Uuid, parent: Option<Uuid>| {
        json!({"id":id,"parent_frame_id":parent,"handedness":"right",
            "translation_si":[0.0,0.0,0.0],"rotation":[[1.0,0.0,0.0],[0.0,1.0,0.0],[0.0,0.0,1.0]]})
    };
    let mut document = json!({
        "schema_version":"rfad.project/0.6","project_id":Uuid::new_v4(),"revision_id":Uuid::new_v4(),
        "parent_revision_ids":[],"metadata":{"name":name,"description":"","created_at":timestamp,"modified_at":timestamp},
        "frames":{"world":frame(world,None),"board":frame(Uuid::new_v4(),Some(world))},
        "parameters":{},"board":null,"extensions":{},
    });
    for key in ["geometry", "materials", "ports", "stackup", "nets", "connections", "targets", "networks", "environment",
        "analysis_definitions", "optimization_studies", "measurement_sets", "manufacturing_profiles", "export_profiles",
        "source_references", "assumptions", "validation_profiles"]
    {
        document[key] = json!([]);
    }
    canonical_bytes(&document)?;
    Ok(document)
}

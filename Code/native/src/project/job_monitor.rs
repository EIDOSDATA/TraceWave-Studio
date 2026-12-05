//! @brief 데스크톱 작업 목록에서 영속 작업과 실제 진행 이벤트를 조회한다.

use super::{CadPurpose, Job, Operation, Project};
use crate::{CadMesh, Error, Result, canonical_hash};
use serde_json::{Value, json};
use std::cmp::Reverse;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

const DESKTOP_CANCEL_REASON: &str = "작업 목록에서 취소";

impl Project
{
    /// @brief 접수된 작업을 진행 중인 순서와 실제 기록 시각으로 정렬해 반환한다.
    pub fn desktop_job_list(&self) -> Vec<Value>
    {
        let mut jobs = self.state.jobs.values().collect::<Vec<_>>();
        jobs.sort_by_key(|job| (!active(job), Reverse(job.accepted_at), job.id));
        jobs.into_iter().map(summary).collect()
    }

    /// @brief 영속 작업의 이벤트를 최신순으로 읽고 조회에 필요한 원본 식별자를 함께 반환한다.
    pub fn desktop_job_events(&self) -> Vec<Value>
    {
        let mut events = self.state.jobs.values().flat_map(|job| job.events.iter().map(move |event| (job, event)))
            .collect::<Vec<_>>();
        events.sort_unstable_by_key(|(job, event)| (Reverse(event["timestamp"].as_i64()), Reverse(job.accepted_at),
            job.id, Reverse(event["seq"].as_u64())));
        events.into_iter().map(|(job, event)| json!({
            "job_id":job.id,"run_id":job.run_id,"scope":title(&job.operation),"revision":input_revision(job),
            "seq":event["seq"],"utc":event["timestamp"].as_i64().map(utc),"state":event["state"],
            "phase":event["phase"],"reason":timeline_reason(event),"error":event["error"]["code"].as_str().map(
                |code| json!({"code":code})),
            "process_id":event["process_id"].as_u64().or_else(|| event["native_process"]["native_process_id"].as_u64()),
            "termination_confirmed":event["termination_confirmed"],"native_reap_ms":event["native_reap_ms"],
        })).collect()
    }

    /// @brief 선택 작업의 봉인 매니페스트를 확인하고 바로 그 실행의 CAD 메시를 연다.
    pub fn desktop_job_cad_mesh(&self, id: Uuid) -> Result<CadMesh>
    {
        let job = self.state.jobs.values().find(|job| job.id == id && geometry_completed(job))
            .ok_or(Error::Conflict("선택한 완료 CAD 형상 작업이 없습니다."))?;
        let (snapshot, worker_sha256) = match &job.operation
        {
            Operation::Cad { snapshot, worker_sha256, .. } => (snapshot, worker_sha256),
            _ => return Err(Error::Integrity("기록된 CAD 작업 종류가 다릅니다.")),
        };
        let reference = result(job)["artifacts"].as_array().into_iter().flatten()
            .find(|artifact| artifact["role"] == "manifest" && uuid(&artifact["run_id"]) == Some(job.run_id))
            .ok_or(Error::Integrity("이 실행의 봉인 CAD 매니페스트가 없습니다."))?;
        let manifest: Value = serde_json::from_slice(&self.read_artifact_reference(reference, 1024 * 1024)?)?;
        if manifest["snapshot"] != *snapshot || uuid(&manifest["run_id"]) != Some(job.run_id) ||
            manifest["projection_purpose"].as_str().unwrap_or("geometry") != "geometry" ||
            manifest["runtime"]["worker_sha256"].as_str() != Some(worker_sha256.as_str())
        {
            return Err(Error::Integrity("CAD 매니페스트의 입력 스냅샷, 실행 또는 투영 목적이 다릅니다."));
        }
        self.decode_cad_mesh(&manifest)
    }

    /// @brief 데스크톱 작업 목록의 취소를 공개 요청과 같은 기록자에 접수한다.
    pub fn cancel_desktop_job(&mut self, id: Uuid) -> Result<Value>
    {
        let job = self.state.jobs.values().find(|job| job.id == id)
            .ok_or(Error::Schema("취소할 작업을 찾을 수 없습니다."))?;
        if matches!(job.state(), "cancel_requested" | "cancelled")
        {
            return self.job_status(id, 0);
        }
        if !can_cancel(job)
        {
            return Err(Error::Conflict("이 상태의 작업에는 새 취소 요청을 접수할 수 없습니다."));
        }
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let epoch = self.issue_epoch(now)?.id;
        let key = format!("gpui-job-cancel-{}", Uuid::new_v4());
        let reason = DESKTOP_CANCEL_REASON;
        let digest = canonical_hash(&json!({"method":"job.cancel","context":{"project_id":self.id()},
            "input":{"job_id":id,"reason":reason}}))?;
        self.cancel_job(epoch, &key, digest, id, reason, now)?;
        self.job_status(id, 0)
    }

    /// @brief 공개 작업 조회와 같은 영속 이벤트, 상태와 산출물을 읽는다.
    pub fn desktop_job_detail(&self, id: Uuid) -> Result<Value>
    {
        let mut detail = self.job_status(id, 0)?;
        if let Some(events) = detail["events"].as_array_mut()
        {
            for event in events
            {
                event["utc"] = event["timestamp"].as_i64().map(utc).into();
            }
        }
        detail["sealed_logs"] = json!(detail["artifacts"].as_array().into_iter().flatten().filter_map(|artifact|
            solver_log_path(&artifact["role"])).collect::<Vec<_>>());
        Ok(detail)
    }

    /// @brief 선택한 완료 해석에 속하는 로그의 원본과 봉인 참조를 읽는다.
    pub fn desktop_job_log(&self, id: Uuid, relative: &str) -> Result<(Vec<u8>, Value)>
    {
        let job = self.state.jobs.values().find(|job| job.id == id && job.state() == "completed"
            && matches!(job.operation, Operation::SolverRun { .. }))
            .ok_or(Error::MissingArtifact("선택한 완료 해석 작업이 없습니다."))?;
        let artifact = job.artifacts.iter().find(|artifact| solver_log_path(&artifact["role"]) == Some(relative))
            .ok_or(Error::MissingArtifact("선택한 작업에 봉인한 로그가 없습니다."))?;
        let suffix = format!("/runs/{}/{relative}", job.run_id);
        if !artifact["uri"].as_str().is_some_and(|uri| uri.ends_with(&suffix))
        {
            return Err(Error::Integrity("봉인한 로그의 실행 경로가 다릅니다."));
        }
        let manifest: Value = serde_json::from_slice(&self.read_solver_manifest(job)?)?;
        self.read_solver_raw(job, &manifest, relative)
    }
}

/// @brief 네이티브 openEMS와 NF2FF가 봉인한 텍스트 로그 역할의 상대 경로를 얻는다.
fn solver_log_path(role: &Value) -> Option<&str>
{
    let path = role.as_str()?.strip_prefix("raw/")?;
    let name = path.rsplit('/').next()?;
    matches!(name, "native.log" | "nf2ff.log").then_some(path)
}

/// @brief 검색 및 복사에 사용하는 설명에서 외부 요청자가 입력한 사유 원문을 제거한다.
fn timeline_reason(event: &Value) -> Option<&'static str>
{
    match event["reason"].as_str()
    {
        Some(DESKTOP_CANCEL_REASON) => Some(DESKTOP_CANCEL_REASON),
        Some(_) => Some("별도 취소 사유 기록"),
        None => None,
    }
}

fn active(job: &Job) -> bool
{
    matches!(job.state(), "queued" | "preparing" | "running" | "postprocessing" | "cancel_requested")
}

fn can_cancel(job: &Job) -> bool
{
    job.state() == "queued" || (job.operation.uses_native_worker()
        && matches!(job.state(), "preparing" | "running" | "postprocessing"))
}

fn result(job: &Job) -> &Value
{
    job.events.last().and_then(|event| event.get("operation_result")).unwrap_or(&Value::Null)
}

fn geometry_completed(job: &Job) -> bool
{
    job.state() == "completed" && matches!(job.operation, Operation::Cad { purpose: CadPurpose::Geometry, .. })
}

/// @brief 접수 당시 고정한 개정이나 완료한 실행의 입력 스냅샷 개정을 반환한다.
fn input_revision(job: &Job) -> Option<Uuid>
{
    job.revision.or_else(|| uuid(&result(job)["snapshot"]["revision_id"])).or_else(|| match &job.operation
    {
        Operation::Cad { snapshot, .. } => uuid(&snapshot["revision_id"]),
        Operation::SolverPlan { plan } => uuid(&plan["snapshot"]["revision_id"]),
        _ => None,
    })
}

fn summary(job: &Job) -> Value
{
    let event = job.events.last().unwrap_or(&Value::Null);
    let operation = &job.operation;
    let result = result(job);
    let revision = input_revision(job);
    let solver_run = (job.state() == "completed" && matches!(operation, Operation::SolverRun { .. })
        && uuid(&result["artifact_id"]) == Some(job.run_id) && result["normalized_result"].is_object()).then_some(job.run_id);
    json!({"id":job.id,"run_id":job.run_id,"title":title(operation),"state":job.state(),"active":active(job),
        "revision":revision,"accepted_utc":utc(job.accepted_at),"phase":event["phase"],"solver_run":solver_run,
        "cad_ready":geometry_completed(job),"output_ready":job.state() == "completed" && !geometry_completed(job)
            && super::export_registry::operation(job).is_some(),"can_cancel":can_cancel(job)})
}

fn title(operation: &Operation) -> &'static str
{
    match operation
    {
        Operation::Open { .. } => "프로젝트 열기",
        Operation::Create { .. } => "프로젝트 생성",
        Operation::Cad { purpose: CadPurpose::Geometry, .. } => "OCCT 형상 계산",
        Operation::Cad { purpose: CadPurpose::Step, .. } => "STEP 발행",
        Operation::CadPreview { .. } => "STEP 원문 검토",
        Operation::CadVerify { .. } => "STEP 재검수",
        Operation::DrawingBuild { .. } => "도면 발행",
        Operation::DrawingVerify { .. } => "도면 재검수",
        Operation::PcbBoardBuild { .. } => "PCB 발행",
        Operation::PcbBoardVerify { .. } => "PCB 재검수",
        Operation::PcbFootprintBuild { .. } => "풋프린트 발행",
        Operation::PcbFootprintVerify { .. } => "풋프린트 재검수",
        Operation::PcbCamBuild { .. } => "CAM 발행",
        Operation::PcbCamVerify { .. } => "CAM 재검수",
        Operation::PcbImportParse { .. } => "PCB 원문 읽기",
        Operation::SolverPlan { .. } => "해석 계획",
        Operation::SolverPrepare { .. } => "해석 준비",
        Operation::SolverRun { .. } => "openEMS 해석",
        Operation::LargeRegister { .. } => "대용량 결과 등록",
        Operation::LargeTransfer { .. } => "대용량 결과 전송",
        Operation::DesignValidate { .. } => "설계 검증",
        Operation::Save => "프로젝트 저장",
        Operation::Snapshot { .. } => "개정 스냅샷",
    }
}

fn uuid(value: &Value) -> Option<Uuid>
{
    value.as_str().and_then(|text| Uuid::parse_str(text).ok())
}

fn utc(timestamp: i64) -> String
{
    OffsetDateTime::from_unix_timestamp(timestamp).ok()
        .and_then(|time| time.format(&Rfc3339).ok()).unwrap_or_else(|| timestamp.to_string())
}

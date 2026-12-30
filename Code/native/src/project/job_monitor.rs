//! @brief 데스크톱 작업 목록에서 영속 작업과 실제 진행 이벤트를 조회한다.

use super::{CadPurpose, Job, Operation, Project};
use super::result_pages::export_files::publish_single;
use crate::{CadMesh, Error, Result, canonical_hash};
use serde_json::{Value, json};
use std::cmp::Reverse;
use std::path::{Path, PathBuf};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

mod design;
#[cfg(test)]
mod event_tests;
mod references;
mod rf_termination;

pub(super) use references::Registrations;

const DESKTOP_CANCEL_REASON: &str = "작업 목록에서 취소";

/// @brief 아직 결과가 표시되지 않을 때 조회할 실제 해석 작업과 상태다.
pub struct DesktopSolverAttempt
{
    pub job: Uuid,
    pub revision: Option<Uuid>,
    pub title: &'static str,
    pub state: String,
    pub active: bool,
    pub is_run: bool,
    pub error_code: Option<String>,
}

/// @brief 검토한 그대로 저장할 읽기 전용 데스크톱 진단 묶음이다.
pub struct PreparedJobDiagnostics
{
    filename: String,
    content: String,
    workspace: PathBuf,
}

impl PreparedJobDiagnostics
{
    /// @brief 저장 선택기에서 기본으로 제안할 이름이다.
    pub fn file_name(&self) -> &str
    {
        &self.filename
    }

    /// @brief 미리 보기와 저장에 같은 진단 본문을 사용한다.
    pub fn content(&self) -> &str
    {
        &self.content
    }

    /// @brief 프로젝트 밖에 같은 바이트를 저장하며 기존 파일을 보존한다.
    pub fn save_to(&self, path: &Path) -> Result<()>
    {
        publish_single(path, &self.workspace, self.content.as_bytes())
    }
}

impl Project
{
    /// @brief 입력 개정에 해당하는 진행 중 작업 또는 최신 해석 작업을 읽는다.
    pub fn desktop_solver_attempt(&self, revision: Option<Uuid>) -> Option<DesktopSolverAttempt>
    {
        let mut candidates: Vec<_> = self.state.jobs.values().filter_map(|job| {
            let order = match job.operation
            {
                Operation::SolverPlan { .. } => 0,
                Operation::SolverPrepare { .. } => 1,
                Operation::SolverRun { .. } => 2,
                _ => return None,
            };
            Some((order,job))
        }).collect();
        candidates.sort_unstable_by_key(|(order,job)| Reverse((active(job),job.accepted_at,*order,job.id)));
        let (job, input) = candidates.into_iter().find_map(|(_,job)| {
            let input = self.desktop_input_revision(job);
            (revision.is_none() || input == revision).then_some((job,input))
        })?;
        Some(attempt(job, input))
    }

    /// @brief 결과 게시 전에 종료한 공개 작업도 봉인 준비 파일에서 입력 개정을 찾는다.
    fn desktop_input_revision(&self, job: &Job) -> Option<Uuid>
    {
        input_revision(job).or_else(|| {
            let reference = match &job.operation
            {
                Operation::SolverPrepare {analysis_plan,..} => analysis_plan,
                Operation::SolverRun {prepared_plan,..} => prepared_plan,
                _ => return None,
            };
            let plan = self.read_solver_artifact(reference).ok()?;
            uuid(&plan["snapshot"]["revision_id"])
        })
    }

    /// @brief 접수된 작업을 진행 중인 순서와 실제 기록 시각으로 정렬해 반환한다.
    pub fn desktop_job_list(&self) -> Vec<Value>
    {
        self.desktop_job_preview(usize::MAX)
    }

    /// @brief 하단 요약에 쓸 작업을 전체 목록과 같은 기준으로 고른다.
    pub fn desktop_job_preview(&self, limit: usize) -> Vec<Value>
    {
        let mut jobs = self.state.jobs.iter().collect::<Vec<_>>();
        let order = |(_, job): &(&Uuid, &Job)| (!active(job), Reverse(job.accepted_at), job.id);
        if jobs.len() > limit
        {
            jobs.select_nth_unstable_by_key(limit, order);
            jobs.truncate(limit);
        }
        jobs.sort_unstable_by_key(order);
        let references = Registrations::read(self);
        jobs.into_iter().map(|(key, job)|
        {
            let (revision, source) = references.describe(self, key, job);
            let mut row = summary(job, revision);
            if let Some(source) = source
            {
                row["reference"] = source;
            }
            row
        }).collect()
    }

    /// @brief 영속 작업의 이벤트를 최신순으로 읽고 조회에 필요한 원본 식별자를 함께 반환한다.
    pub fn desktop_job_events(&self) -> Vec<Value>
    {
        self.desktop_event_preview(usize::MAX)
    }

    /// @brief 최근 이벤트를 고른 뒤 등록 키별로 원래 입력 개정과 참조 출처를 한 번만 확인한다.
    pub fn desktop_event_preview(&self, limit: usize) -> Vec<Value>
    {
        let mut events = self.state.jobs.iter().flat_map(|(key, job)|
        {
            job.events.iter().map(move |event| (key, job, event))
        }).collect::<Vec<_>>();
        let order = |(_, job, event): &(&Uuid, &Job, &Value)| (Reverse(event["timestamp"].as_i64()),
            Reverse(job.accepted_at), job.id, Reverse(event["seq"].as_u64()));
        if events.len() > limit
        {
            events.select_nth_unstable_by_key(limit, order);
            events.truncate(limit);
        }
        events.sort_unstable_by_key(order);
        let references = Registrations::read(self);
        let mut sources = std::collections::BTreeMap::new();
        events.into_iter().map(|(key, job, event)|
        {
            let (revision, source) = sources.entry(*key).or_insert_with(|| references.describe(self, key, job));
            let mut row = json!({
                "job_id":job.id, "run_id":job.run_id, "scope":title(&job.operation), "revision":*revision,
                "seq":event["seq"], "utc":event["timestamp"].as_i64().map(utc), "state":event["state"],
                "phase":event["phase"], "reason":timeline_reason(event),
                "error":event["error"]["code"].as_str().map(|code| json!({"code":code})),
                "process_id":event_pid(event), "termination_confirmed":event["termination_confirmed"],
                "native_reap_ms":event["native_reap_ms"],
            });
            if let Some(source) = source
            {
                row["reference"] = source.clone();
            }
            row
        }).collect()
    }

    /// @brief 권위 있는 작업 상태와 지정된 진단 필드로 선택 작업의 JSON을 작성한다.
    pub fn prepare_desktop_job_diagnostics(&self, id: Uuid) -> Result<PreparedJobDiagnostics>
    {
        let job = self.state.jobs.values().find(|job| job.id == id)
            .ok_or(Error::NotFound("진단 묶음을 검토할 작업이 없습니다."))?;
        let events = job.events.iter().map(diagnostic_event).collect::<Vec<_>>();
        let data = json!({
            "schema":"tracewave.desktop-diagnostics/0.1",
            "runtime":{"platform":std::env::consts::OS,"architecture":std::env::consts::ARCH,
                "core_version":env!("CARGO_PKG_VERSION")},
            "project":{"project_id":self.id(),"current_revision":self.head(),"saved_revision":self.saved_revision()},
            "job":{"job_id":job.id,"run_id":job.run_id,"scope":title(&job.operation),"state":diagnostic_state(job.state()),
                "accepted_utc":utc(job.accepted_at),"input_revision":self.desktop_input_revision(job),"event_count":events.len()},
            "events":events,
        });
        let mut content = serde_json::to_string_pretty(&data)?;
        content.push('\n');
        Ok(PreparedJobDiagnostics {
            filename: format!("TraceWave-진단-{id}.json"),
            content,
            workspace: self.protected_workspace().to_owned(),
        })
    }

    /// @brief 3D 보기에서 최근 완료한 형상 계산의 봉인 메시를 연다.
    pub fn desktop_latest_geometry_mesh(&self) -> Result<Option<CadMesh>>
    {
        let latest = self.state.latest_geometry_job.or_else(|| self.state.jobs.values().filter(|job| geometry_completed(job))
            .max_by_key(|job| (job.accepted_at, job.id)).map(|job| job.id));
        latest.map(|id| self.desktop_job_cad_mesh(id)).transpose()
    }

    /// @brief 선택 작업의 봉인 매니페스트를 확인하고 바로 그 실행의 CAD 메시를 연다.
    pub fn desktop_job_cad_mesh(&self, id: Uuid) -> Result<CadMesh>
    {
        let job = self.state.jobs.values().find(|job| job.id == id && geometry_completed(job))
            .ok_or(Error::Conflict("선택한 완료 CAD 형상 작업이 없습니다."))?;
        self.read_geometry_job_mesh(job)
    }

    /// @brief 과거 형상에서 원본을 찾을 때 현재 화면의 실행만 다시 검증한다.
    pub fn desktop_cad_mesh_for_run(&self, run_id: Uuid) -> Result<CadMesh>
    {
        let job = self.state.jobs.values().find(|job| job.run_id == run_id && geometry_completed(job))
            .ok_or(Error::Integrity("표시 중인 CAD 실행을 찾을 수 없습니다."))?;
        self.read_geometry_job_mesh(job)
    }

    fn read_geometry_job_mesh(&self, job: &Job) -> Result<CadMesh>
    {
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
        if let Some(job) = self.state.jobs.values().find(|job| job.id == id
            && job.state() == "completed" && matches!(job.operation, Operation::SolverRun { .. }))
        {
            match self.desktop_solver_termination(job)
            {
                Ok(Some(termination)) => detail["native_termination"] = termination,
                Ok(None) => {},
                Err(error) => detail["native_termination_error"] = json!(error.to_string()),
            }
        }
        Ok(detail)
    }

    /// @brief 고정 RF 사례와 설계 해석을 구분해 원래 봉인한 입력과 실행 기록에서 종료 근거를 읽는다.
    fn desktop_solver_termination(&self, job: &Job) -> Result<Option<Value>>
    {
        let manifest: Value = serde_json::from_slice(&self.read_solver_manifest(job)?)?;
        if manifest["provenance"]["analysis_profile"] == crate::solver::NATIVE_REFERENCE_PROFILE
            || result(job)["profile"] == crate::solver::NATIVE_REFERENCE_PROFILE
        {
            return rf_termination::read(self, job, &manifest).map(Some);
        }
        if manifest["schema"] != "tracewave.openems-run/0.1"
        {
            return Ok(None);
        }
        let (bytes, _) = self.read_solver_raw(job,&manifest,"case.json")?;
        let case: Value = serde_json::from_slice(&bytes)?;
        let Some(limit) = case["timesteps"].as_u64() else
        {
            return Err(Error::Integrity("봉인한 최대 계산 단계가 없습니다."));
        };
        let Some(ratio) = case["end_criterion"].as_f64() else
        {
            return Err(Error::Integrity("봉인한 잔류 에너지 기준이 없습니다."));
        };
        let rows: Vec<_> = manifest["runs"].as_array().into_iter().flatten().filter_map(|row| {
            let stats = &row["statistics"];
            let (port, steps) = (row["excited_port"].as_u64()?,stats["timesteps"].as_u64()?);
            (stats["state"] == "end_criterion_reached" && steps < limit).then(|| json!({
                "state":stats["state"],"excited_port":port,"timesteps":steps,"max_timesteps":limit,
                "target_energy_ratio":ratio,"elapsed_seconds":stats["elapsed_seconds"],
            }))
        }).collect();
        if rows.is_empty()
        {
            return Ok(None);
        }
        let reused = manifest["provenance"]["execution_mode"] == "postprocess_only";
        Ok(Some(json!({"runs":rows,"reused":reused})))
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

/// @brief 숫자, 상태 분류와 기록 유무만 진단 파일의 작업 이벤트에 포함한다.
fn diagnostic_event(event: &Value) -> Value
{
    json!({
        "seq":event["seq"].as_u64(),"utc":event["timestamp"].as_i64().map(utc),
        "state":event["state"].as_str().and_then(diagnostic_state),
        "phase":event["phase"].as_str().and_then(diagnostic_state),
        "process_id":event_pid(event),
        "termination_confirmed":event["termination_confirmed"].as_bool(),
        "native_reap_ms":event["native_reap_ms"].as_f64(),
        "error_recorded":event["error"].is_object(),
        "reason_recorded":event["reason"].is_string(),
    })
}

/// @brief 작업 기록에서 알려진 수명 상태만 진단 파일에 옮긴다.
fn diagnostic_state(value: &str) -> Option<&str>
{
    matches!(value, "queued" | "preparing" | "running" | "postprocessing" | "cancel_requested" |
        "cancelled" | "completed" | "failed" | "interrupted").then_some(value)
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

pub(super) fn active(job: &Job) -> bool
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
pub(super) fn input_revision(job: &Job) -> Option<Uuid>
{
    job.revision.or_else(|| uuid(&result(job)["snapshot"]["revision_id"])).or_else(|| match &job.operation
    {
        Operation::Cad { snapshot, .. } => uuid(&snapshot["revision_id"]),
        Operation::SolverPlan { plan } => uuid(&plan["snapshot"]["revision_id"]),
        _ => None,
    })
}

/// @brief 조회 범위와 관계없이 동일 작업의 입력 개정과 마지막 상태를 보존한다.
fn attempt(job: &Job, revision: Option<Uuid>) -> DesktopSolverAttempt
{
    let error_code = job.events.last().and_then(|event| event["error"]["code"].as_str()).map(str::to_owned);
    DesktopSolverAttempt
    {
        job: job.id,
        revision,
        title: title(&job.operation),
        state: job.state().to_owned(),
        active: active(job),
        is_run: matches!(job.operation, Operation::SolverRun { .. }),
        error_code,
    }
}

/// @brief 게시된 정규 결과와 실행 ID가 일치하는 해석만 과거 완료 기록으로 인정한다.
fn published_run(job: &Job) -> Option<Uuid>
{
    let result = result(job);
    (job.state() == "completed" && matches!(job.operation, Operation::SolverRun { .. })
        && uuid(&result["artifact_id"]) == Some(job.run_id) && result["normalized_result"].is_object()).then_some(job.run_id)
}

fn summary(job: &Job, revision: Option<Uuid>) -> Value
{
    let event = job.events.last().unwrap_or(&Value::Null);
    let operation = &job.operation;
    let solver_run = published_run(job);
    json!({"id":job.id,"run_id":job.run_id,"title":title(operation),"state":job.state(),"active":active(job),
        "revision":revision,"accepted_utc":utc(job.accepted_at),"phase":event["phase"],"solver_run":solver_run,
        "cad_ready":geometry_completed(job),"output_ready":job.state() == "completed" && !geometry_completed(job)
            && super::export_registry::operation(job).is_some(),"can_cancel":can_cancel(job)})
}

pub(super) fn title(operation: &Operation) -> &'static str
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

/// @brief 작업자 시작 또는 종료 기록에 들어 있는 프로세스 식별자를 읽는다.
pub(super) fn event_pid(event: &Value) -> Option<u64>
{
    event["process_id"].as_u64().or_else(|| event["native_process"]["native_process_id"].as_u64())
}

fn uuid(value: &Value) -> Option<Uuid>
{
    value.as_str().and_then(|text| Uuid::parse_str(text).ok())
}

pub(super) fn utc(timestamp: i64) -> String
{
    OffsetDateTime::from_unix_timestamp(timestamp).ok()
        .and_then(|time| time.format(&Rfc3339).ok()).unwrap_or_else(|| timestamp.to_string())
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn diagnostic_event_uses_only_classified_and_typed_fields()
    {
        let event = json!({"seq":4,"timestamp":1,"state":"cancelled","phase":"secret-phase",
            "process_id":16496,"termination_confirmed":true,"native_reap_ms":13.5985,
            "reason":"secret-reason","error":{"code":"secret-code","message_ko":"secret-message"},
            "operation_result":{"path":"secret-path"}});
        let entry = diagnostic_event(&event);
        assert_eq!(entry["process_id"], 16496);
        assert_eq!(entry["state"], "cancelled");
        assert_eq!(entry["utc"], "1970-01-01T00:00:01Z");
        assert_eq!(entry["reason_recorded"], true);
        assert_eq!(entry["error_recorded"], true);
        assert!(entry["phase"].is_null());
        assert!(!entry.to_string().contains("secret"));
        assert_eq!(timeline_reason(&event), Some("별도 취소 사유 기록"));
    }
}

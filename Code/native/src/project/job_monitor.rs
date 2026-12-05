//! @brief 데스크톱 작업 목록에서 영속 작업과 실제 진행 이벤트를 조회한다.

use super::{CadPurpose, Job, Operation, Project};
use crate::Result;
use serde_json::{Value, json};
use std::cmp::Reverse;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

impl Project
{
    /// @brief 접수된 작업을 진행 중인 순서와 실제 기록 시각으로 정렬해 반환한다.
    pub fn desktop_job_list(&self) -> Vec<Value>
    {
        let mut jobs = self.state.jobs.values().collect::<Vec<_>>();
        jobs.sort_by_key(|job| (!active(job), Reverse(job.accepted_at), job.id));
        jobs.into_iter().map(summary).collect()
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
        Ok(detail)
    }
}

fn active(job: &Job) -> bool
{
    matches!(job.state(), "queued" | "preparing" | "running" | "postprocessing" | "cancel_requested")
}

fn summary(job: &Job) -> Value
{
    let event = job.events.last().unwrap_or(&Value::Null);
    let operation = &job.operation;
    let result = &event["operation_result"];
    let revision = job.revision.or_else(|| uuid(&result["snapshot"]["revision_id"])).or_else(|| match operation
    {
        Operation::Cad { snapshot, .. } => uuid(&snapshot["revision_id"]),
        Operation::SolverPlan { plan } => uuid(&plan["snapshot"]["revision_id"]),
        _ => None,
    });
    let solver_run = (job.state() == "completed" && matches!(operation, Operation::SolverRun { .. })
        && uuid(&result["artifact_id"]) == Some(job.run_id) && result["normalized_result"].is_object()).then_some(job.run_id);
    json!({"id":job.id,"run_id":job.run_id,"title":title(operation),"state":job.state(),"active":active(job),
        "revision":revision,"accepted_utc":utc(job.accepted_at),"phase":event["phase"],"solver_run":solver_run})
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

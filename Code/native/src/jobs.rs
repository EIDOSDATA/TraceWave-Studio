//! @brief 공개 원본 저장과 스냅샷 작업의 영속 요청과 이벤트다.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

pub(crate) const MAX_JOBS: usize = 512;
pub(crate) const MAX_QUEUE: usize = 32;

/// @brief OCCT 결과가 화면 표시용인지 STEP 발행용인지 영속 상태에 보존한다.
#[derive(Clone, Copy, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CadPurpose
{
    #[default]
    Geometry,
    Step,
}

impl CadPurpose
{
    fn is_geometry(&self) -> bool
    {
        *self == Self::Geometry
    }

    pub fn as_str(self) -> &'static str
    {
        match self
        {
            Self::Geometry => "geometry",
            Self::Step => "step",
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
pub(crate) enum Operation
{
    Open { summary: bool },
    Create { path: String, initial: Value, summary: bool },
    Cad {
        snapshot: Value,
        worker_sha256: String,
        #[serde(default, skip_serializing_if = "CadPurpose::is_geometry")]
        purpose: CadPurpose,
    },
    CadPreview { preview: Value },
    DrawingBuild { input: Value },
    DrawingVerify { original_job_id: Uuid, manifest_sha256: String },
    PcbBoardBuild { input: Value },
    PcbBoardVerify { original_job_id: Uuid, manifest_sha256: String },
    PcbFootprintBuild { input: Value },
    PcbFootprintVerify { original_job_id: Uuid, manifest_sha256: String },
    PcbCamBuild { input: Value },
    PcbCamVerify { original_job_id: Uuid, manifest_sha256: String },
    PcbImportParse { upload_id: Uuid, runtime: Value },
    CadVerify { original_job_id: Uuid, manifest_sha256: String, worker_sha256: String },
    SolverPlan { plan: Value },
    SolverPrepare { analysis_plan: Value, prepared_id: Uuid, budget_seconds: f64 },
    SolverRun {
        prepared_plan: Value,
        budget_seconds: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        raw_result_id: Option<Uuid>,
    },
    LargeRegister { intake: crate::project::large_results::Intake },
    LargeTransfer { id: Uuid },
    DesignValidate { purpose: crate::project::DesignPurpose },
    Save,
    Snapshot { description: String, snapshot_id: Uuid },
}

impl Operation
{
    pub fn uses_native_worker(&self) -> bool
    {
        self.uses_cad_worker() || self.uses_large_worker() || matches!(self,Self::SolverRun { .. })
    }

    pub fn uses_large_worker(&self) -> bool
    {
        matches!(self,Self::LargeRegister {..} | Self::LargeTransfer {..})
    }

    pub fn uses_cad_worker(&self) -> bool
    {
        matches!(self,Self::Cad { .. } | Self::CadVerify { .. })
    }

    /// @brief PCB 읽기와 같은 교환 슬롯을 쓰는 보존 작업을 구분한다.
    pub fn uses_exchange_slot(&self) -> bool
    {
        matches!(self,Self::Cad {purpose:CadPurpose::Step,..} | Self::CadVerify {..}
            | Self::DrawingBuild {..} | Self::DrawingVerify {..}
            | Self::PcbBoardBuild {..} | Self::PcbBoardVerify {..}
            | Self::PcbFootprintBuild {..} | Self::PcbFootprintVerify {..}
            | Self::PcbCamBuild {..} | Self::PcbCamVerify {..} | Self::PcbImportParse {..})
    }
}

pub(crate) struct JobRequest
{
    pub epoch: Uuid,
    pub key: String,
    pub digest: String,
    pub expected: Option<Uuid>,
    pub operation: Operation,
}

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Job
{
    pub id: Uuid,
    pub run_id: Uuid,
    pub accepted_at: i64,
    pub expires_at: i64,
    pub request_digest: String,
    pub revision: Option<Uuid>,
    pub operation: Operation,
    pub events: Vec<Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artifacts: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_limit_bytes: Option<u64>,
}

impl Job
{
    pub fn accept(request_digest: String, revision: Option<Uuid>, operation: Operation, now: i64) -> Self
    {
        let mut job = Self {
            id:Uuid::new_v4(), run_id:Uuid::new_v4(), accepted_at:now,
            expires_at:now + crate::project::RETENTION_SECONDS, request_digest, revision, operation,
            events:Vec::new(), artifacts:Vec::new(), output_limit_bytes:None,
        };
        job.add_event("queued", now, None);
        job
    }

    pub fn add_event(&mut self, state: &str, now: i64, extra: Option<(&str, Value)>)
    {
        let mut event = json!({
            "seq": self.events.len() + 1, "state": state, "timestamp": now,
            "run_id":self.run_id,"phase":state,"progress_basis":"indeterminate",
        });
        if let Some((key, value)) = extra
        {
            event[key] = value;
        }
        self.events.push(event);
    }

    pub fn state(&self) -> &str
    {
        self.events.last().and_then(|event| event["state"].as_str()).unwrap_or("interrupted")
    }

    pub fn ack(&self) -> Value
    {
        let mut response = json!({"job_id": self.id, "state": "queued", "events_cursor": 1});
        if let Operation::PcbImportParse {upload_id,..} = &self.operation
        {
            response["upload_id"] = json!(upload_id);
        }
        response
    }

    pub fn status(&self, cursor: usize) -> Option<Value>
    {
        let events = self.events.get(cursor..)?;
        let artifacts = self.events.last().and_then(|event| event["operation_result"]["artifacts"].as_array())
            .unwrap_or(&self.artifacts);
        let mut result = json!({
            "job_id":self.id, "state":self.state(), "events_cursor":self.events.len(),
            "events":events, "artifacts":artifacts,
        });
        if self.operation.uses_native_worker() && self.events.iter().any(|event| event.get("process_id").is_some())
        {
            result["native_worker_attached"] = json!(true);
        }
        Some(result)
    }

    pub fn cancel_queued(&mut self, reason: &str, now: i64) -> Value
    {
        if self.state() == "queued"
        {
            self.add_event("cancel_requested", now, Some(("reason", reason.into())));
            self.add_event("cancelled", now, None);
        }
        json!({"job_id":self.id,"state":self.state(),"events_cursor":self.events.len()})
    }
}

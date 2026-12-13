//! @brief 성공 작업의 원래 실행과 같은 입력 개정으로 등록한 목록 행만 바로 연다.

use super::{DesktopSolverAttempt, EmptyView, Project, Scope, Value, array, attempt};
use serde_json::json;
use uuid::Uuid;

/// @brief 작업과 계산 원본, 입력 개정이 함께 같아야 같은 게시물이다.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Publication
{
    job: Uuid,
    run: Uuid,
    revision: Uuid,
}

impl Publication
{
    /// @brief 준비 완료와 실행 완료를 구분하고 종료 이벤트·목록의 실행 식별자를 교차 확인한다.
    pub(super) fn read(job: &DesktopSolverAttempt, status: &Value, page: &Value) -> Option<Self>
    {
        let event = array(&status["events"]).last()?;
        let result = &event["operation_result"];
        let record = Self
        {
            job: job.job,
            run: serde_json::from_value(result["artifact_id"].clone()).ok()?,
            revision: job.revision?,
        };
        if !record.matches(job) || status["job_id"] != json!(record.job) || status["state"] != "completed"
            || event["state"] != "completed" || event["run_id"] != json!(record.run)
            || result["snapshot"]["revision_id"] != json!(record.revision) || !result["normalized_result"].is_object()
        {
            return None;
        }
        let listed = array(&page["items"]).iter().any(|row|
        {
            row["has_dataset"] == true && row["result_state"] == "completed"
                && row["source"] == record.source() && row["source_revision_id"] == json!(record.revision)
        });
        listed.then_some(record)
    }

    /// @brief 같은 개정에서 뒤이어 접수한 다른 작업에 이전 실행 버튼을 연결하지 않는다.
    pub(super) fn matches(self, job: &DesktopSolverAttempt) -> bool
    {
        job.job == self.job && job.revision == Some(self.revision) && job.is_run && !job.active && job.state == "completed"
    }

    /// @brief 새 원본은 목록의 행 번호 대신 봉인된 실행 ID로 조회한다.
    pub(super) fn source(self) -> Value
    {
        json!({"kind":"solver", "artifact_id":self.run})
    }
}

impl EmptyView
{
    /// @brief 상태 파일은 매 프레임 읽지 않고 결과 목록이 갱신된 시점에만 작업 상세를 대조한다.
    pub(in crate::result_view) fn remember_publication(&mut self, project: &Project, scope: Scope, page: &Value)
    {
        self.publication = None;
        if !matches!(scope, Scope::Current | Scope::Solver)
            || !array(&page["items"]).iter().any(|row| row["source"]["kind"] == "solver")
        {
            return;
        }
        if let Some(job) = attempt(project, scope)
            && job.is_run && !job.active && job.state == "completed"
            && let Ok(status) = project.desktop_job_detail(job.job)
        {
            self.publication = Publication::read(&job, &status, page);
        }
    }
}

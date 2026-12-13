//! @brief 검토 요청이 가리킨 프로젝트·실행 및 선택 이벤트를 진단의 허용 필드와 대조한다.

use super::{Uuid, Value, identity};
use tracewave_core::{Error, Result};

/// @brief 과거 이벤트의 상태는 그 순번과 비교하고 작업의 최종 상태는 마지막 기록과만 비교한다.
pub(super) fn checked_job(content: &str, selected: &Value, project: Uuid, head: Uuid) -> Result<Value>
{
    let data: Value = serde_json::from_str(content)?;
    let job = &data["job"];
    let events = data["events"].as_array().ok_or(Error::Integrity("조회한 진단에 이벤트 목록이 없습니다."))?;
    if data["schema"] != "tracewave.desktop-diagnostics/0.1"
        || identity(&data["project"]["project_id"]) != Some(project)
        || identity(&data["project"]["current_revision"]) != Some(head)
        || identity(&job["job_id"]).is_none() || job["job_id"] != selected["job_id"]
        || identity(&job["run_id"]).is_none() || job["run_id"] != selected["run_id"]
        || job["input_revision"] != selected["revision"]
        || job["event_count"].as_u64() != Some(events.len() as u64)
        || !events.last().is_some_and(|event| job["state"] == event["state"])
    {
        return Err(Error::Integrity("진단 묶음의 작업, 실행 또는 입력 개정이 선택한 기록과 다릅니다."));
    }
    let mut candidates = events.iter().filter(|event| event["seq"] == selected["seq"]);
    let matches = candidates.next().is_some_and(|event|
    {
        event["seq"].is_u64() && event["state"] == selected["state"] && event["utc"] == selected["utc"]
            && event["process_id"] == selected["process_id"] && event["termination_confirmed"] == selected["termination_confirmed"]
    });
    if !matches || candidates.next().is_some()
    {
        return Err(Error::Integrity("진단의 선택 이벤트가 누락·중복되었거나 기록 내용이 다릅니다."));
    }
    Ok(job.clone())
}

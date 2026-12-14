//! @brief 복구 조회에서 작업 이벤트와 발행 원문을 검증한다. 기록자·작업자·실행 대기를 열지 않는다.

use super::*;
use crate::project::job_monitor::{active, event_pid, input_revision, title, utc};

/// @brief 원래 접수의 입력만 대조한다. 기록되지 않은 입력을 현재 개정으로 대신하지 않는다.
fn verify_input(path: &Path, header: &DesktopProjectHeader, state: &State, input: Uuid) -> Result<()>
{
    if state.quarantined_revisions.contains(&input)
    {
        return Err(Error::Integrity("영수증이 참조하는 입력 개정이 격리되어 있습니다."));
    }
    if input != header.head && input != header.saved
    {
        header.read_document(path, input)?;
    }
    Ok(())
}

/// @brief 동일한 작업 ID가 둘 이상이면 취소 응답이나 작업 기록의 대상을 임의로 고르지 않는다.
fn registered_job(state: &State, id: Uuid) -> Result<&crate::jobs::Job>
{
    let mut matches = state.jobs.values().filter(|entry| entry.id == id);
    let job = matches.next().ok_or(Error::Integrity("작업 ID가 등록되지 않았습니다."))?;
    if matches.next().is_some() || job.events.is_empty() || job.events[0]["state"] != "queued"
        || job.events[0]["timestamp"] != job.accepted_at
    {
        return Err(Error::Integrity("작업의 최초 접수 기록을 확인할 수 없습니다."));
    }
    Ok(job)
}

/// @brief 작업 ID와 실행 ID, 각 이벤트의 소유자와 순서를 대조하고 마지막 기록 시점의 상태를 반환한다.
pub(super) fn job(path: &Path, header: &DesktopProjectHeader, state: &State, id: Uuid) -> Result<Value>
{
    job_report(path, header, state, registered_job(state, id)?)
}

/// @brief 작업 자체와 취소 응답은 같은 이벤트 열을 검증하고 표시한다.
fn job_report(path: &Path, header: &DesktopProjectHeader, state: &State, job: &crate::jobs::Job) -> Result<Value>
{
    let mut closed = false;
    let run = json!(job.run_id);
    for (index, event) in job.events.iter().enumerate()
    {
        if closed || event["run_id"] != run || event["seq"].as_u64() != Some(index as u64 + 1)
            || event["timestamp"].as_i64().is_none()
        {
            return Err(Error::Integrity("작업의 실행 ID 또는 이벤트 순서가 일치하지 않습니다."));
        }
        closed = match event["state"].as_str()
        {
            Some("queued") if index == 0 => false,
            Some("preparing" | "running" | "postprocessing" | "cancel_requested") => false,
            Some("completed" | "cancelled" | "interrupted" | "failed") => true,
            _ => return Err(Error::Integrity("작업 이벤트의 상태를 확인할 수 없습니다.")),
        };
    }
    let input = input_revision(job);
    if let Some(revision) = input
    {
        verify_input(path, header, state, revision)?;
    }
    Ok(json!({
        "kind": "job", "id": job.id, "input": input, "title": title(&job.operation), "run": job.run_id,
        "state": job.state(), "active": active(job), "events": job.events.len(), "accepted": utc(job.accepted_at),
        "pid": job.events.iter().rev().find_map(event_pid),
    }))
}

/// @brief 취소 요청의 응답 시점과 마지막 작업 이벤트를 구분한다. 조회로 취소를 다시 요청하지 않는다.
pub(super) fn cancellation(path: &Path, header: &DesktopProjectHeader, state: &State, key: Uuid) -> Result<Value>
{
    let receipt = state.cancellations.get(&key)
        .ok_or(Error::Integrity("취소 응답이 등록되지 않았습니다."))?;
    let response = &receipt.response;
    let id = serde_json::from_value(response["job_id"].clone())
        .map_err(|_| Error::Integrity("취소 요청의 대상 작업 ID가 올바르지 않습니다."))?;
    let target = registered_job(state, id)?;
    let mut verified = job_report(path, header, state, target)?;
    let cursor = response["events_cursor"].as_u64().and_then(|number| usize::try_from(number).ok())
        .filter(|number| *number > 0)
        .ok_or(Error::Integrity("취소 응답에 유효한 작업 이벤트 순번이 없습니다."))?;
    let event = target.events.get(cursor - 1)
        .ok_or(Error::Integrity("취소 응답이 가리키는 작업 이벤트가 없습니다."))?;
    if event["state"] != response["state"] || event["state"] == "queued"
    {
        return Err(Error::Integrity("취소 당시의 응답과 작업 이벤트가 일치하지 않습니다."));
    }
    verified["kind"] = json!("cancellation");
    verified["cancel_state"] = event["state"].clone();
    verified["cancel_cursor"] = json!(cursor);
    Ok(verified)
}

/// @brief 같은 묶음의 여러 접수 기록은 허용하되 다른 응답이나 파일을 같은 발행으로 표시하지 않는다.
pub(super) fn publication(path: &Path, header: &DesktopProjectHeader, state: &State, id: Uuid) -> Result<Value>
{
    let entry = state.publications.get(&id).filter(|item| item.package_id == id)
        .ok_or(Error::Integrity("발행 기록과 묶음 ID를 확인할 수 없습니다."))?;
    let published = serde_json::to_value(entry)?;
    let mut count = 0;
    for receipt in state.archive_receipts.values()
    {
        if receipt.response["package_id"] == published["package_id"]
        {
            if receipt.response != published
            {
                return Err(Error::Integrity("발행 영수증과 묶음 기록이 다릅니다."));
            }
            count += 1;
        }
    }
    let revision = entry.verify_recovery(path, header.project_id)?;
    verify_input(path, header, state, revision)?;
    Ok(json!({
        "kind": "publication", "id": id, "input": revision, "profile": entry.profile, "receipts": count,
        "snapshot": published["snapshot_id"], "bytes": published["artifact"]["bytes"],
        "sha256": published["artifact"]["sha256"], "review": published["review_hash"],
    }))
}

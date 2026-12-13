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

/// @brief 작업 ID와 실행 ID, 각 이벤트의 소유자와 순서를 대조하고 마지막 기록 시점의 상태를 반환한다.
pub(super) fn job(path: &Path, header: &DesktopProjectHeader, state: &State, id: Uuid) -> Result<Value>
{
    let mut matches = state.jobs.values().filter(|entry| entry.id == id);
    let job = matches.next().ok_or(Error::Integrity("작업 ID가 등록되지 않았습니다."))?;
    if matches.next().is_some() || job.events.is_empty() || job.events[0]["state"] != "queued"
        || job.events[0]["timestamp"] != job.accepted_at
    {
        return Err(Error::Integrity("작업의 최초 접수 기록을 확인할 수 없습니다."));
    }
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
        "kind": "job", "id": id, "input": input, "title": title(&job.operation), "run": job.run_id,
        "state": job.state(), "active": active(job), "events": job.events.len(), "accepted": utc(job.accepted_at),
        "pid": job.events.iter().rev().find_map(event_pid),
    }))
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

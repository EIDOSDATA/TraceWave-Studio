//! @brief 취소 당시의 응답과 조회 시점의 기록을 대조하고 취소 동작과 조회를 구별한다.

use super::*;

const CANCEL: &str = "  취소 응답  ";

/// @brief 작업과 취소 요청을 서로 다른 키로 한 번씩 접수한다.
fn cancelled(path: &Path) -> Result<(Project, Uuid, Uuid)>
{
    let mut project = create(path)?;
    let epoch = project.issue_epoch(100)?.id;
    let response = project.admit_job(JobRequest
    {
        epoch, key: "처음 접수".to_owned(), digest: "2".repeat(64), expected: Some(project.head()),
        operation: Operation::Open { summary: true },
    }, 101)?;
    let id = serde_json::from_value(response["job_id"].clone())?;
    project.cancel_job(epoch, CANCEL, "3".repeat(64), id, "검수 취소", 102)?;
    Ok((project, epoch, id))
}

/// @brief 원래 작업 ID는 작업 자체만 가리키고 취소 키로만 응답 시점이 표시된다.
#[test]
fn replay_and_read_keep_one_cancellation() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("취소 응답 보존");
    let (mut project, epoch, id) = cancelled(&path)?;
    let source = project.desktop_request_source();
    let file = path.join(STATE_FILE);
    let original = fs::read(&file)?;
    let report = source.lookup_request_key(epoch, CANCEL)?;
    assert_eq!(report["identity"], json!(id));
    assert_eq!(report["receipt"]["kind"], "cancellation");
    assert_eq!(report["receipt"]["cancel_state"], "cancelled");
    assert_eq!(report["receipt"]["cancel_cursor"], 3);
    assert_eq!(report["receipt"]["events"], 3);
    assert!(!report.to_string().contains(CANCEL));
    assert!(source.lookup_request_key(epoch, CANCEL.trim())?["receipt"].is_null());
    let job = source.lookup_request_id(id)?;
    assert_eq!(job["receipt"]["kind"], "job");
    assert!(job["receipt"].get("cancel_cursor").is_none());
    let again = project.cancel_job(epoch, CANCEL, "3".repeat(64), id, "검수 취소", 103)?;
    assert_eq!(again["state"], report["receipt"]["cancel_state"]);
    drop(project);
    assert_eq!(DesktopRecoveryPreview::read(&path)?.lookup_request_key(&path, epoch, CANCEL)?, report);
    assert_eq!(fs::read(file)?, original);
    Ok(())
}

/// @brief 취소 요청 수락 후 종료가 기록된 경우와 존재하지 않는 시점·작업·상태를 구분한다.
#[test]
fn cancellation_requires_the_recorded_event_and_owner() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("취소 시점 검증");
    let (project, epoch, id) = cancelled(&path)?;
    let source = project.desktop_request_source();
    drop(project);
    let file = path.join(STATE_FILE);
    let key = external_key(epoch, CANCEL)?.to_string();
    let mut data: Value = serde_json::from_slice(&fs::read(&file)?)?;
    let reply = |owner: Uuid, state: &str, cursor: u64|
    {
        json!({ "job_id": owner, "state": state, "events_cursor": cursor })
    };
    data["cancellations"][&key]["response"] = reply(id, "cancel_requested", 2);
    fs::write(&file, serde_json::to_vec(&data)?)?;
    let report = source.lookup_request_key(epoch, CANCEL)?;
    assert_eq!(report["receipt"]["cancel_state"], "cancel_requested");
    assert_eq!(report["receipt"]["state"], "cancelled");
    for invalid in [
        reply(id, "cancelled", 0), reply(id, "queued", 1), reply(id, "cancelled", 2),
        reply(id, "completed", 3), reply(id, "cancelled", u64::MAX), reply(Uuid::new_v4(), "cancelled", 3),
    ]
    {
        data["cancellations"][&key]["response"] = invalid;
        let bytes = serde_json::to_vec(&data)?;
        fs::write(&file, &bytes)?;
        assert!(matches!(source.lookup_request_key(epoch, CANCEL), Err(Error::Integrity(_))));
        assert_eq!(fs::read(&file)?, bytes);
    }
    Ok(())
}

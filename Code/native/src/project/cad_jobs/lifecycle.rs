//! @brief STEP 취소·재전송과 실제 작업자가 없는 복구의 증명 범위를 검증한다.

mod worker;

use super::*;

/// @brief 실행 파일이 필요 없는 대기 단계까지 별도 STEP 요청을 기록한다.
fn queued(project: &mut Project, key: &str) -> (Uuid, Uuid)
{
    let epoch = project.issue_epoch(100).unwrap().id;
    let request = JobRequest
    {
        epoch, key: key.to_owned(), digest: sha256(key.as_bytes()), expected: None,
        operation: Operation::Cad
        {
            snapshot: json!({"revision_id":project.saved_revision()}),
            worker_sha256: "1".repeat(64),
            purpose: CadPurpose::Step,
        },
    };
    let response = project.admit_job(request, 100).unwrap();
    (epoch, serde_json::from_value(response["job_id"].clone()).unwrap())
}

/// @brief 대기 중 닫기와 명시 취소를 구분하고 재접수로 취소·작업이 중복되지 않는지 확인한다.
#[test]
fn queued_cancel_and_replay_keep_one_receipt_and_no_worker()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("STEP 대기");
    let initial = serde_json::from_slice(include_bytes!("../../../tests/fixtures/initial.json")).unwrap();
    let mut project = Project::create(&path, &initial).unwrap();
    let original = project.saved_revision();
    let (epoch, id) = queued(&mut project, "step-queue");
    project.stop_desktop_solver().unwrap();
    assert_eq!(project.job_status(id, 0).unwrap()["state"], "queued");
    let digest = sha256(b"cancel");
    let cancelled = project.cancel_job(epoch, "cancel", digest.clone(), id, "대기 취소", 101).unwrap();
    assert_eq!(cancelled["state"], "cancelled");
    drop(project);

    let mut project = Project::open(&path).unwrap();
    let before = fs::read(path.join("state.json")).unwrap();
    assert_eq!(project.cancel_job(epoch, "cancel", digest, id, "대기 취소", 102).unwrap(), cancelled);
    assert!(project.cancel_job(epoch, "cancel", sha256(b"different"), id, "다른 요청", 103).is_err());
    let status = project.cancel_desktop_job(id).unwrap();
    assert_eq!(status["events_cursor"], 3);
    assert_eq!(status["events"][1]["state"], "cancel_requested");
    assert_eq!(status["events"][2]["state"], "cancelled");
    assert!(status["events"][2].get("termination_confirmed").is_none());
    assert!(status.get("native_worker_attached").is_none());
    assert_eq!(status["artifacts"], json!([]));
    assert_eq!(project.state.cancellations.len(), 1);
    assert_eq!(queued(&mut project, "step-queue"), (epoch, id));
    assert_eq!(fs::read(path.join("state.json")).unwrap(), before);
    let (_, retry) = queued(&mut project, "step-retry");
    assert_ne!(retry, id);
    assert_eq!(project.job_status(retry, 0).unwrap()["state"], "queued");
    assert_eq!(project.job_status(id, 0).unwrap(), status);
    assert_eq!(project.saved_revision(), original);
}

/// @brief 이전 연결의 PID만 남았을 때 게시 결과나 작업자 종료 확인을 새로 만들지 않는다.
#[test]
fn interrupted_step_does_not_invent_a_termination_confirmation()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("이전 실행");
    let initial = serde_json::from_slice(include_bytes!("../../../tests/fixtures/initial.json")).unwrap();
    let mut project = Project::create(&path, &initial).unwrap();
    let (_, id) = queued(&mut project, "step-interrupt");
    let mut state = project.state.clone();
    let job = state.jobs.values_mut().find(|job| job.id == id).unwrap();
    job.add_event("running", 101, Some(("process_id", json!(16496))));
    project.publish_state(state).unwrap();
    drop(project);

    let mut project = Project::open(&path).unwrap();
    project.tick_cad(None, 102).unwrap();
    project.tick_cad(None, 103).unwrap();
    let status = project.job_status(id, 2).unwrap();
    assert_eq!(status["events"].as_array().unwrap().len(), 1);
    assert_eq!(status["state"], "interrupted");
    assert!(status["events"][0].get("termination_confirmed").is_none());
    assert_eq!(status["artifacts"], json!([]));
    assert!(!project.has_cad_work());
    assert!(project.cancel_desktop_job(id).is_err());
}

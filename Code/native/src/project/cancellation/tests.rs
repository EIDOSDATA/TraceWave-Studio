//! @brief 독립 사본에서 원자적 파일 게시와 완료 이벤트 기록 사이의 호스트 종료를 재현한다.

use super::*;
use crate::project::recorded_fixture::open_copy;
use serde_json::json;

/// @brief 마지막 완료 이벤트만 쓰지 못한 상태에서 첫 작업 조회 전에 요청하는 취소를 재현한다.
fn late_request(mut project: Project, id: Uuid, previous_solver: Option<Uuid>) -> Project
{
    let root = project.root.clone();
    let saved = project.saved_revision();
    let original = project.job_status(id, 0).unwrap();
    assert_eq!(original["state"], "completed");
    let mut state = project.state.clone();
    let job = state.jobs.values_mut().find(|job| job.id == id).unwrap();
    let event = job.events.pop().unwrap();
    job.artifacts.clear();
    if let Some(previous) = previous_solver
    {
        assert_eq!(job.state(), "postprocessing");
        state.latest_solver_job = Some(previous);
    }
    else
    {
        assert_eq!(job.state(), "running");
        state.latest_cad_job = state.latest_geometry_job;
    }
    project.publish_state(state).unwrap();
    drop(project);

    let mut project = Project::open(&root).unwrap();
    let recovered = project.cancel_desktop_job(id).unwrap();
    assert_eq!(recovered["state"], "completed", "{recovered}");
    assert_eq!(recovered["events_cursor"], original["events_cursor"]);
    assert_eq!(recovered["artifacts"], original["artifacts"]);
    let events = recovered["events"].as_array().unwrap();
    assert_eq!(events.last().unwrap()["operation_result"], event["operation_result"]);
    assert!(!events.iter().any(|event| event["state"] == "cancel_requested"));
    drop(project);

    let reopened = Project::open(&root).unwrap();
    assert_eq!(reopened.job_status(id, 0).unwrap(), recovered);
    assert_eq!(reopened.saved_revision(), saved);
    reopened
}

/// @brief 게시된 STEP의 여섯 산출물이 늦은 취소 요청으로 미등록 상태가 되지 않는다.
#[test]
#[ignore = "439의 STEP 승인 원본이 필요합니다."]
fn published_step_survives_cancellation_before_the_first_poll()
{
    let root = tempfile::tempdir().unwrap();
    let project = open_copy("TRACEWAVE_S50_STEP", root.path(), "Rust",
        "f7a87bd00a8ff59f863e0abbc2368b958ed2948f57830eb4495cba2a3d256689");
    let id = Uuid::parse_str("5c7b0713-2fc2-4084-8316-1aa029a52b79").unwrap();
    let publication = project.latest_cad();
    assert_eq!(publication["job_id"], json!(id));
    let reopened = late_request(project, id, None);
    assert_eq!(reopened.latest_cad(), publication);
    assert_eq!(reopened.job_status(id, 0).unwrap()["artifacts"].as_array().unwrap().len(), 6);
}

/// @brief 게시한 17점의 완료를 복구해도 기존 실행의 S11은 원래 실행 번호로 계속 조회한다.
#[test]
#[ignore = "436 P11의 대기 재열기 완료 원본이 필요합니다."]
fn published_network_survives_cancellation_and_keeps_the_previous_s11()
{
    let root = tempfile::tempdir().unwrap();
    let project = open_copy("TRACEWAVE_P11_REOPEN", root.path(), "대기 재열기",
        "fbb9b2807eae69fd3f96220ce8b56c134f8beb122f005bb3c2c52d1c3dcef94a");
    let id = Uuid::parse_str("7f3b7b6a-533e-4dec-b369-654319fb569f").unwrap();
    let run = Uuid::parse_str("75e644c8-c0e0-46d6-bf5e-5f600cc22390").unwrap();
    let previous = Uuid::parse_str("f6da59a0-0d30-45f9-a476-4033388ee56f").unwrap();
    let old_run = Uuid::parse_str("25ebf92e-a091-4616-94ce-642b3bde1d3c").unwrap();
    let before = project.solver_samples(old_run).unwrap();
    assert_eq!(before["samples"][0]["frequency_hz"].as_f64(), Some(2e9));
    let samples = project.solver_samples(run).unwrap();
    assert_eq!(samples["samples"].as_array().unwrap().len(), 17);
    let reopened = late_request(project, id, Some(previous));
    assert_eq!(reopened.state.latest_solver_job, Some(id));
    assert_eq!(reopened.solver_samples(run).unwrap(), samples);
    assert_eq!(reopened.solver_samples(old_run).unwrap(), before);
}

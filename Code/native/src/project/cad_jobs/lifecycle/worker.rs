//! @brief 실행 중인 실제 OCCT 작업자와 본창 종료 경로에서 중단과 명시 취소를 구분한다.

use super::*;
use crate::DesktopOutputRequest;
use crate::project::recorded_fixture::open_copy;

/// @brief 실제 STEP 접수를 시작하고 실행 이벤트에 기록한 PID를 반환한다.
fn running(project: &mut Project, review: &Value, worker: &Path) -> (Uuid, u64)
{
    let queued = project.begin_desktop_output(DesktopOutputRequest::Step { review }, Some(worker)).unwrap();
    assert_eq!(queued["state"], "queued");
    let id = serde_json::from_value(queued["job_id"].clone()).unwrap();
    let started = project.tick_desktop_output(id, Some(worker)).unwrap().unwrap();
    assert_eq!(started["state"], "running", "{started}");
    let status = project.job_status(id, 0).unwrap();
    (id, status["events"][1]["process_id"].as_u64().unwrap())
}

/// @brief 작업자 종료 직후와 재열기 뒤에 같은 마지막 이벤트와 원래 STEP 결과를 확인한다.
#[test]
#[ignore = "439의 STEP 승인 원본과 네이티브 OCCT 작업자가 필요합니다."]
fn closing_a_running_step_reaps_the_worker_and_preserves_the_previous_publication()
{
    let worker = PathBuf::from(std::env::var_os("TRACEWAVE_CAD_WORKER").unwrap());
    let root = tempfile::tempdir().unwrap();
    let mut project = open_copy("TRACEWAVE_S50_STEP", root.path(), "Rust",
        "f7a87bd00a8ff59f863e0abbc2368b958ed2948f57830eb4495cba2a3d256689");
    let path = project.root.clone();
    let previous = project.latest_cad();
    let original = project.saved_revision();
    let posted = Uuid::parse_str("5c7b0713-2fc2-4084-8316-1aa029a52b79").unwrap();
    let digest = "30465105d59de64d0e2e4aaf8d8874385f05ae396a3c7e104cab6e34992e4392";
    let source = project.step_source(posted, digest).unwrap();
    let review = project.preview_output_step(&source.snapshot, true).unwrap();
    let receipts = project.state.cancellations.len();
    let mut prior = posted;
    for (cancel, expected, count) in [(false, "interrupted", 3), (true, "cancelled", 4)]
    {
        let (id, pid) = running(&mut project, &review, &worker);
        assert_ne!(id, prior);
        assert!(pid > 0);
        if cancel
        {
            let requested = project.cancel_desktop_job(id).unwrap();
            assert_eq!(requested["state"], "cancel_requested");
            assert_eq!(project.cancel_desktop_job(id).unwrap(), requested);
        }
        project.stop_desktop_solver().unwrap();
        let status = project.job_status(id, 0).unwrap();
        assert_eq!(status["state"], expected);
        assert_eq!(status["events_cursor"], count);
        let last = status["events"].as_array().unwrap().last().unwrap();
        assert_eq!(last["native_process"]["native_process_id"], pid);
        assert_eq!(last["native_process"]["process_reaped"], true);
        assert_eq!(last["termination_confirmed"], true);
        assert!(last["native_reap_ms"].as_f64().is_some_and(|ms| ms >= 0.));
        assert_eq!(status["artifacts"], json!([]));
        assert!(!project.has_cad_work());
        drop(project);

        project = Project::open(&path).unwrap();
        assert_eq!(project.desktop_output().unwrap().unwrap()["state"], expected);
        assert_eq!(project.job_status(id, 0).unwrap(), status);
        assert_eq!(project.latest_cad(), previous);
        assert_eq!(project.step_source(posted, digest).unwrap().files, source.files);
        assert_eq!(project.saved_revision(), original);
        project.acknowledge_desktop_output(id).unwrap();
        prior = id;
    }
    assert_eq!(project.state.cancellations.len(), receipts + 1);
}

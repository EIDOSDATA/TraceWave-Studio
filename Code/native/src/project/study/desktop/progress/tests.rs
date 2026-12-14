//! @brief 실제 단일 급전 연구에서 취소와 명시적 재개 및 재열기 복구를 검증한다.

use super::*;
use crate::project::{DesktopStudyAction, solver_review_fixture};
use std::fs;
use std::thread;
use std::time::{Duration, Instant};

/// @brief 직접 계산과 재사용 모두 기준 격자를 제외하고 완료한 반복만 세며 빈 단계와 중복을 거절한다.
#[test]
fn field_progress_counts_only_distinct_finished_rounds()
{
    let mut adaptive = json!({"limits":{"max_rounds":2},"baseline_reused":false});
    let pending: StudyCase = serde_json::from_value(json!({
        "grid_mm":0.4, "analysis_plan":{}, "estimated_memory_bytes":153594368
    })).unwrap();
    let mut cases = vec![pending.clone()];
    assert_eq!(field_progress(&adaptive, &cases).unwrap()["completed_rounds"], 0);
    adaptive["baseline_reused"] = json!(true);
    assert!(field_progress(&adaptive, &cases).is_err());
    cases[0].prepared_plan = Some(json!({}));
    cases[0].result_id = Some(Uuid::new_v4());
    assert_eq!(field_progress(&adaptive, &cases).unwrap(),
        json!({"max_rounds":2,"baseline_reused":true,"completed_rounds":0}));
    adaptive["baseline_reused"] = json!(false);
    cases[0].attempts.push(Uuid::new_v4());
    for round in 1..=2
    {
        cases.push(pending.clone());
        assert_eq!(field_progress(&adaptive, &cases).unwrap()["completed_rounds"], round - 1);
        cases[round].prepared_plan = Some(json!({}));
        cases[round].attempts.push(Uuid::new_v4());
        cases[round].result_id = Some(Uuid::new_v4());
        assert_eq!(field_progress(&adaptive, &cases).unwrap()["completed_rounds"], round);
    }
    cases[1].result_id = cases[0].result_id;
    assert!(field_progress(&adaptive, &cases).is_err());
    cases[1].result_id = None;
    assert!(field_progress(&adaptive, &cases).is_err());
}

/// @brief 지정한 단계에 도달할 때까지만 연구에 슬롯을 제공한다.
fn advance(project: &mut Project, study: Uuid, field: &str, target: &str) -> Value
{
    let deadline = Instant::now() + Duration::from_secs(30);
    loop
    {
        project.tick_desktop_study(study).unwrap();
        let progress = project.desktop_study_progress(study).unwrap();
        if progress["cases"][0][field] == target
        {
            return progress;
        }
        assert!(progress["active"] == true && Instant::now() < deadline, "{progress}");
        thread::sleep(Duration::from_millis(10));
    }
}

/// @brief 제어 요청을 두 번 보내고 같은 영수증 및 상태 파일을 확인한다.
fn request(project: &mut Project, study: Uuid, action: DesktopStudyAction)
{
    let key = Uuid::new_v4();
    let accepted = project.control_desktop_study(study, action, key).unwrap();
    let state = fs::read(project.root.join("state.json")).unwrap();
    assert_eq!(project.control_desktop_study(study, action, key).unwrap(), accepted);
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
}

/// @brief 대기 중인 준비와 실행 중인 해석을 각각 취소하고 완료된 준비를 다시 사용한다.
#[test]
#[ignore = "단일 급전 승인 사본과 실제 openEMS 환경이 필요합니다."]
fn cancel_running_study_then_reopen_an_interrupted_retry()
{
    use DesktopStudyAction::{Cancel, Resume, Start};
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("후보 작업 기록");
    let (source, condition) = solver_review_fixture::single_port();
    let mut project = Project::create(&path, &source).unwrap();
    let revision = project.saved_revision();
    let spec = project.desktop_study_seed(revision, condition).unwrap()["specification"].clone();
    let input = project.begin_desktop_study(revision, condition, Uuid::new_v4(), spec, 95.0).unwrap();
    let receipt = project.publish_desktop_study(input.compute().unwrap()).unwrap();
    let study: Uuid = serde_json::from_value(receipt["study_id"].clone()).unwrap();
    request(&mut project, study, Start);
    project.tick_desktop_study(study).unwrap();
    request(&mut project, study, Cancel);
    let stopped = advance(&mut project, study, "prepare", "cancelled");
    assert!(stopped.get("field_adaptive").is_none());
    assert_eq!(stopped["state"], "cancelled");
    drop(project);

    let mut project = Project::open(&path).unwrap();
    assert_eq!(project.desktop_study_progress(study).unwrap(), stopped);
    request(&mut project, study, Resume);
    let running = advance(&mut project, study, "solve", "running");
    assert_eq!(running["cases"][0]["prepare"], "completed");
    request(&mut project, study, Cancel);
    let cancelled = advance(&mut project, study, "solve", "cancelled");
    let attempts = &cancelled["cases"][0]["attempts"];
    assert_eq!(cancelled["state"], "cancelled");
    assert_eq!(attempts.as_array().unwrap().len(), 3);
    assert_eq!(attempts[0]["state"], "cancelled");
    assert_eq!(attempts[1]["state"], "completed");
    assert_eq!(attempts[2]["phase"], "solve");
    assert_eq!(attempts[2]["state"], "cancelled");
    assert_eq!(attempts[2]["job_id"], running["current_job"]);
    assert!(cancelled["cases"][0]["result_id"].is_null());
    request(&mut project, study, Resume);
    project.tick_desktop_study(study).unwrap();
    drop(project);

    let mut restored = Project::open(&path).unwrap();
    let interrupted = restored.desktop_study_progress(study).unwrap();
    assert_eq!(interrupted["state"], "interrupted");
    assert_eq!(interrupted["active"], false);
    assert_eq!(interrupted["cases"][0]["attempt_count"], 4);
    let history = interrupted["cases"][0]["attempts"].as_array().unwrap();
    assert_eq!(&history[..3], attempts.as_array().unwrap());
    assert_eq!(history[3]["phase"], "solve");
    assert_eq!(history[3]["state"], "interrupted");
    restored.tick_desktop_study(study).unwrap();
    assert_eq!(restored.desktop_study_progress(study).unwrap(), interrupted);
    assert_eq!(restored.read_revision(revision).unwrap(), source);

    let edit = restored.apply_desktop_object_name(revision, Uuid::new_v4(), "board",
        Uuid::from_u128(1), "연구 후 개명").unwrap();
    restored.save(edit.new_revision).unwrap();
    let archived = restored.desktop_study_progress(study).unwrap();
    assert_eq!(archived["source_revision_matches_current"], false);
    assert_eq!(archived["source_revision"], json!(revision));
    assert_eq!(archived["cases"], interrupted["cases"]);

    let case = &mut restored.state.studies.get_mut(&study).unwrap().cases[0];
    case.attempts.push(case.attempts[0]);
    assert!(matches!(restored.desktop_study_progress(study), Err(Error::Integrity(_))));
}

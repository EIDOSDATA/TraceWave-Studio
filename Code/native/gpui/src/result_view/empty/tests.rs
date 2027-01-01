//! @brief 새 해석의 완료 게시, 기존 목록과 기록하지 않은 관측의 구분을 검증한다.

use super::controls::Controls;
use super::{DesktopSolverAttempt, Publication, message};
use serde_json::{Value, json};
use uuid::Uuid;

/// @brief 목록의 행 번호와 작업 ID가 서로 다른 독립 실행을 만든다.
fn sample() -> (DesktopSolverAttempt, Value, Value)
{
    let job = Uuid::from_u128(11);
    let revision = Uuid::from_u128(22);
    let run = Uuid::from_u128(33);
    let attempt = DesktopSolverAttempt
    {
        job,
        revision: Some(revision),
        title: "openEMS 해석",
        state: "completed".to_owned(),
        active: false,
        is_run: true,
        error_code: None,
    };
    let status = json!({"job_id":job, "state":"completed", "events":[
        {"state":"running", "run_id":run},
        {"state":"completed", "run_id":run, "operation_result":{
            "artifact_id":run, "snapshot":{"revision_id":revision}, "normalized_result":{"sha256":"a"}
        }}
    ]});
    let page = json!({"items":[
        {"has_dataset":true, "source":{"kind":"network", "dataset_id":Uuid::from_u128(44)}},
        {"source":{"kind":"solver", "artifact_id":run}, "source_revision_id":revision,
            "result_state":"completed", "has_dataset":true}
    ]});
    (attempt, status, page)
}

/// @brief 동일 작업·입력·등록 실행이 모두 확인되어야 완료 원본을 바로 열 수 있다.
#[test]
fn published_result_requires_the_same_run_and_revision_in_event_and_catalog()
{
    let (job, status, page) = sample();
    let record = Publication::read(&job, &status, &page).unwrap();
    assert_eq!(record.source(), page["items"][1]["source"]);
    assert_eq!(message(Some(&job), true, true, true).0, "해석 결과가 등록되었습니다");
    for path in ["/job_id", "/state", "/events/1/state", "/events/1/run_id",
        "/events/1/operation_result/artifact_id", "/events/1/operation_result/normalized_result",
        "/events/1/operation_result/snapshot/revision_id"]
    {
        let mut changed = status.clone();
        *changed.pointer_mut(path).unwrap() = Value::Null;
        assert!(Publication::read(&job, &changed, &page).is_none(), "{path}");
    }
    for path in ["/items/1/source/artifact_id", "/items/1/source_revision_id", "/items/1/result_state", "/items/1/has_dataset"]
    {
        let mut changed = page.clone();
        *changed.pointer_mut(path).unwrap() = Value::Null;
        assert!(Publication::read(&job, &status, &changed).is_none(), "{path}");
    }
}

/// @brief 가져온 자료가 있어도 실패·취소·진행 중 작업의 결과가 새로 등록됐다고 표시하지 않는다.
#[test]
fn previous_sources_do_not_imply_a_successful_run()
{
    let (mut job, status, page) = sample();
    for (state, active, expected) in [
        ("queued", true, "해석 작업 진행 중"),
        ("preparing", true, "해석 작업 진행 중"),
        ("running", true, "해석 작업 진행 중"),
        ("postprocessing", true, "해석 작업 진행 중"),
        ("cancel_requested", true, "해석 작업 진행 중"),
        ("cancelled", false, "해석 작업 취소"),
        ("failed", false, "해석 작업 실패"),
        ("interrupted", false, "해석 작업 중단"),
    ]
    {
        job.state = state.to_owned();
        job.active = active;
        assert!(Publication::read(&job, &status, &page).is_none());
        assert_eq!(message(Some(&job), false, true, true).0, expected);
    }
}

/// @brief 해석 준비의 완료, 빈 목록, 미기록 및 원본 선택 대기는 각각 다른 상태이다.
#[test]
fn preparation_is_distinct_from_an_empty_or_unrecorded_source()
{
    let (mut job, status, page) = sample();
    job.is_run = false;
    assert!(Publication::read(&job, &status, &page).is_none());
    assert_eq!(message(Some(&job), false, false, false).0, "아직 조회할 해석 결과가 없습니다");
    assert_eq!(message(None, false, false, false).0, "아직 조회할 결과가 없습니다");
    assert_eq!(message(None, false, false, true).0, "복소 자료 미기록");
    assert_eq!(message(None, false, true, true).0, "결과 원본을 선택하십시오.");
}

/// @brief 빈 프로젝트에서 파일 가져오기와 해석 입력을 안내하고, 등록된 원본의 선택과 구분한다.
#[test]
fn first_visit_offers_import_and_review_without_suggesting_a_missing_source()
{
    let (_, next) = message(None, false, false, false);
    assert!(next.contains("기존 결과 파일을 가져오거나"));
    assert!(next.contains("해석 입력"));
    assert_ne!(next, message(None, false, true, true).1);
    assert_ne!(next, message(None, false, false, true).1);
}

/// @brief 같은 작업으로 복귀해도 이전 조회의 접근성 단추를 다시 살리지 않는다.
#[test]
fn returning_to_the_same_job_expires_the_previous_controls()
{
    let (job, _, _) = sample();
    let generation = Uuid::new_v4();
    let original = Controls::new(generation, Some(&job));
    let redraw = Controls::new(generation, Some(&job));
    let returned = Controls::new(Uuid::new_v4(), Some(&job));
    assert!(original == redraw);
    assert_eq!(original.id(), redraw.id());
    assert!(original != returned);
    assert_ne!(original.id(), returned.id());
}

/// @brief 같은 개정의 다른 작업이나 입력 개정 변경 시 작업을 열기 전에 이전 조작을 거부한다.
#[test]
fn a_command_is_bound_to_the_displayed_attempt_and_revision()
{
    let (mut job, _, _) = sample();
    let generation = Uuid::new_v4();
    let original = Controls::new(generation, Some(&job));
    assert!(original != Controls::new(generation, None));
    let id = job.job;
    job.job = Uuid::new_v4();
    assert!(original != Controls::new(generation, Some(&job)));
    job.job = id;
    job.revision = Some(Uuid::new_v4());
    assert!(original != Controls::new(generation, Some(&job)));
}

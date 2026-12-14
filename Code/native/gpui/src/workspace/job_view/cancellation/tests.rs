//! @brief 과거 접근성 실행과 현재 선택의 충돌을 작업자 없이 재현한다.

use super::*;
use serde_json::json;

/// @brief 같은 개정의 대기 발행과 실행 중인 작업을 서로 다른 식별자로 구성한다.
fn task(job: u128, run: u128, state: &str) -> (Value, Value)
{
    let row = json!({
        "id":Uuid::from_u128(job), "run_id":Uuid::from_u128(run), "state":state,
        "revision":Uuid::from_u128(9), "active":true, "can_cancel":true
    });
    let detail = json!({
        "job_id":row["id"], "state":state,
        "events":[{"state":state, "run_id":row["run_id"]}]
    });
    (row, detail)
}

/// @brief 같은 상세를 그릴 때만 내부 노드를 유지하고 재진입한 같은 작업에 이전 취소를 전달하지 않는다.
#[test]
fn reselection_invalidates_the_original_cancel_node()
{
    let (row, detail) = task(1, 11, "queued");
    let first = Uuid::new_v4();
    let next = Uuid::new_v4();
    let request = Request::capture(first, &row).unwrap();
    assert_eq!(request.element_id(), Request::capture(first, &row).unwrap().element_id());
    assert!(request.owns(first, Some(request.job)));
    assert!(!request.owns(first, None));
    assert!(!request.owns(first, Some(Uuid::from_u128(2))));
    assert!(!request.owns(next, Some(request.job)));
    let replacement = Request::capture(next, &row).unwrap();
    assert_ne!(request.element_id(), replacement.element_id());
    assert!(replacement.owns(next, Some(request.job)));
    assert!(replacement.matches(&row, &detail));
}

/// @brief 새 실행과 단계가 취소 가능해도 직전 단추는 무효이며 취소 요청과 종료 뒤에는 새 단추가 없다.
#[test]
fn changed_run_phase_or_permission_invalidates_pending_cancel()
{
    let generation = Uuid::new_v4();
    let (row, _) = task(1, 11, "queued");
    let request = Request::capture(generation, &row).unwrap();
    for (job, run, state) in [(2, 11, "queued"), (1, 12, "queued"), (1, 11, "preparing"),
        (1, 11, "running"), (1, 11, "postprocessing")]
    {
        let (changed, detail) = task(job, run, state);
        let current = Request::capture(generation, &changed).unwrap();
        assert_ne!(request.element_id(), current.element_id());
        assert!(!request.matches(&changed, &detail));
        assert!(current.matches(&changed, &detail));
    }
    for state in ["cancel_requested", "cancelled", "completed", "interrupted", "failed"]
    {
        let (changed, detail) = task(1, 11, state);
        assert!(Request::capture(generation, &changed).is_none());
        assert!(!request.matches(&changed, &detail));
    }
    for field in ["can_cancel", "active", "id", "run_id"]
    {
        let (mut changed, detail) = task(1, 11, "queued");
        changed[field] = json!(false);
        assert!(Request::capture(generation, &changed).is_none());
        assert!(!request.matches(&changed, &detail));
    }
}

/// @brief 목록만 같고 코어 상세가 누락되거나 마지막 이벤트가 다른 작업에는 취소를 전달하지 않는다.
#[test]
fn cancellation_requires_the_latest_matching_core_event()
{
    let (row, detail) = task(1, 11, "running");
    let request = Request::capture(Uuid::new_v4(), &row).unwrap();
    assert!(request.matches(&row, &detail));
    assert!(!request.matches(&row, &Value::Null));
    let mut changed = detail.clone();
    changed["job_id"] = json!(Uuid::from_u128(2));
    assert!(!request.matches(&row, &changed));
    changed = detail.clone();
    changed["events"][0]["run_id"] = json!(Uuid::from_u128(12));
    assert!(!request.matches(&row, &changed));
    changed = detail;
    changed["events"][0]["state"] = json!("cancel_requested");
    assert!(!request.matches(&row, &changed));
}

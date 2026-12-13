//! @brief 과거 선택과 현재 작업 상태를 분리하고 다른 작업의 진단은 거절한다.

use super::source::checked_job;
use serde_json::json;
use uuid::Uuid;

/// @brief 실행 중 이벤트를 읽어도 중단된 작업이 실행 중으로 되돌아가지 않는다.
#[test]
fn historical_event_does_not_replace_current_state_or_input()
{
    let project = Uuid::from_u128(1);
    let head = Uuid::from_u128(2);
    let job = Uuid::from_u128(3);
    let run = Uuid::from_u128(4);
    let selected = json!({"job_id":job, "run_id":run, "seq":3, "revision":"과거 입력", "state":"running",
        "process_id":14748, "utc":"2026-12-06T16:04:14Z"});
    let data = json!({"schema":"tracewave.desktop-diagnostics/0.1", "project":{"project_id":project,"current_revision":head},
        "job":{"job_id":job,"run_id":run,"input_revision":"과거 입력","state":"interrupted","event_count":2},
        "events":[{"seq":3,"process_id":14748,"state":"running","utc":selected["utc"]},{"seq":4,"state":"interrupted"}]});
    let result = checked_job(&data.to_string(), &selected, project, head).unwrap();
    assert_eq!(result["state"], "interrupted");
    for key in ["job_id", "run_id", "revision", "seq", "state", "termination_confirmed", "process_id", "utc"]
    {
        let mut wrong = selected.clone();
        wrong[key] = json!("다른 입력");
        assert!(checked_job(&data.to_string(), &wrong, project, head).is_err(), "{key}");
    }
    assert!(checked_job(&data.to_string(), &selected, head, project).is_err());
    let mut duplicate = data.clone();
    duplicate["events"][1]["seq"] = json!(3);
    assert!(checked_job(&duplicate.to_string(), &selected, project, head).is_err());
}

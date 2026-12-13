//! @brief 과거 작업의 검색 조건과 종료 근거가 현재 편집 상태에 따라 바뀌지 않는지 확인한다.

use super::*;
use serde_json::json;

/// @brief 상태와 작업 번호, 한글 설명을 동시에 만족해야 검색에 포함한다.
#[test]
fn matches_event_labels_and_authoritative_identity()
{
    let row = json!({"utc":"2026-12-05T23:13:45Z","scope":"STEP 발행","state":"cancelled","phase":"cancelled",
        "job_id":"3992f8db-be4d-4c80-ad6d-1dc9b3a74bb7","termination_confirmed":true});
    assert!(matches_query(&row, "발행 3992f8db 종료"));
    assert!(matches_query(&row, "step cancelled"));
    assert!(!matches_query(&row, "발행 완료"));
}

/// @brief 중단 작업의 과거 실행 이벤트를 프로세스 종료 확인으로 취급하지 않는다.
#[test]
fn running_row_can_be_found_by_input_and_pid_without_confirming_exit()
{
    let row = json!({"scope":"해석", "state":"running", "phase":"running", "revision":"f77d73f9",
        "seq":3, "process_id":14748, "job_id":"a856454f", "run_id":"2077fe1f"});
    assert!(matches_query(&row, "a856454f 2077fe1f 실행 중 f77d73f9 14748"));
    assert!(!matches_query(&row, "중단"));
    assert!(!row_label(&row).contains("종료 확인"));
}

/// @brief 단계명과 다른 상태값 및 기록 순번도 함께 조회할 수 있다.
#[test]
fn empty_message_keeps_the_record_number_and_state()
{
    let row = json!({"state":"completed", "seq":7, "phase":"output"});
    assert_eq!(event_stage(&row), "output");
    assert!(matches_query(&row, "이벤트 7 완료"));
}

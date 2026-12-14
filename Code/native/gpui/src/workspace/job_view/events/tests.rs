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

/// @brief 시각·식별자·순번에 같은 숫자가 있어도 단위가 붙은 검색은 그 격자만 선택한다.
#[test]
fn grid_search_matches_the_exact_spacing_with_or_without_a_space()
{
    let mut row = json!({
        "utc":"2026-12-05T23:13:42Z", "scope":"해석", "state":"completed", "seq":2,
        "job_id":"a856454f", "run_id":"2077fe1f", "revision":"f77d73f9",
        "reference":{"kind":"standalone", "grid_mm":2.0, "phase":"solve"}
    });
    assert!(matches_query(&row, "단독 참조 2 mm 해석"));
    assert!(matches_query(&row, "2mm 2077fe1f 완료"));
    assert!(!matches_query(&row, "2.5 mm"));
    row["reference"]["grid_mm"] = json!(2.5);
    assert!(matches_query(&row, "2.5mm 해석"));
    assert!(!matches_query(&row, "2 mm"));
    assert!(!matches_query(&row, "2mm"));
    assert!(!matches_query(&row, "5 mm"));
    row["reference"]["grid_mm"] = json!(3.0);
    assert!(!matches_query(&row, "2 mm"));
    assert!(matches_query(&row, "3 mm a856454f f77d73f9"));
}

/// @brief 캠페인 번호와 단계로 선택할 때 일반 범위나 설명에 든 해석이라는 말이 다른 단계를 섞지 않는다.
#[test]
fn campaign_search_distinguishes_solver_phase_from_event_state_and_message()
{
    let mut row = json!({
        "scope":"해석 실행", "state":"failed", "phase":"failed", "seq":3, "reason":"해석 중단",
        "reference":{"kind":"campaign", "campaign":"987ee04a-15b9-427f-a853-f52b7228bd88",
            "grid_mm":2.5, "phase":"postprocess"}
    });
    assert!(matches_query(&row, "rf 검증 재후처리 2.5 mm 987ee04a-15b9-427f-a853-f52b7228bd88"));
    assert!(matches_query(&row, "987ee04a 2.5mm failed"));
    assert!(!matches_query(&row, "987ee04b"));
    assert!(!matches_query(&row, "해석"));
    row["reference"]["phase"] = json!("prepare");
    assert!(matches_query(&row, "준비 987ee04a"));
    assert!(!matches_query(&row, "2.5 mm 해석"));
    row["reference"]["phase"] = json!("solve");
    assert!(matches_query(&row, "2.5 mm 해석 987ee04a"));
    assert!(!matches_query(&row, "재후처리"));
}

/// @brief 실행의 준비 상태는 준비 작업과 분리하고 상태 코드 검색은 그대로 허용한다.
#[test]
fn preparing_an_execution_is_not_a_preparation_job()
{
    for phase in ["solve", "postprocess"]
    {
        let row = json!({"state":"preparing", "phase":"preparing", "seq":2,
            "reference":{"kind":"campaign","phase":phase,"grid_mm":2.5}});
        assert!(!matches_query(&row, "준비 2.5 mm"));
        assert!(matches_query(&row, "preparing 2.5 mm"));
    }
}

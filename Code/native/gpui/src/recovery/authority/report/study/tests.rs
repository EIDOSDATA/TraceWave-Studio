//! @brief 등록과 이후 제어 응답을 바꿔 읽지 않는지 확인한다.

use super::*;
use serde_json::json;

/// @brief 취소 요청이 있던 연구를 다시 실행해 완료해도 당시 응답은 유지한다.
#[test]
fn control_rows_keep_original_response_and_last_state()
{
    for (method, action, response, label) in [
        ("create", "등록", "ready", "준비됨"), ("start", "시작", "running", "실행 중"),
        ("cancel", "취소", "cancel_requested", "취소 요청"), ("resume", "재개", "resuming", "재개 중"),
    ]
    {
        let item = json!({"action":method, "response_state":response, "state":"completed",
            "name":"도체 폭 후보", "study_type":"sweep", "controls":3});
        let rows = overview(&item);
        assert_eq!(rows[0].2, "도체 폭 후보");
        assert_eq!(rows[1].2, "설계 스윕");
        assert_eq!(rows[2].2, action);
        assert_eq!(rows[3].2, label);
        assert_eq!(rows[4].2, "완료");
        assert_eq!(evidence(&item)[0].2, "3건");
        assert!(!summary(&item).contains("취소됐습니다"));
    }
    let late = json!({"action":"cancel", "response_state":"completed", "state":"completed"});
    assert!(summary(&late).contains("이미 완료"));
}

/// @brief 아직 실행하지 않은 등록과 현재 실행 중인 연구의 안내 및 근거를 구분한다.
#[test]
fn registration_exposes_only_applicable_evidence()
{
    let mut item = json!({"action":"create", "state":"ready", "active":false, "study_type":"grid"});
    assert!(summary(&item).contains("실행 전"));
    assert_eq!(overview(&item)[1].2, "격자 연구");
    assert_eq!(evidence(&item).len(), 4);
    item["active"] = json!(true);
    item["state"] = json!("running");
    assert!(summary(&item).contains("다시 실행하지 마세요"));
    item["study_type"] = json!("adaptive");
    item["baseline_reused"] = json!(true);
    assert_eq!(overview(&item)[1].2, "전계 적응 연구");
    assert_eq!(evidence(&item)[2].2, "완료 실행 재사용");
    item["baseline_reused"] = json!(false);
    assert_eq!(evidence(&item)[2].2, "새 기준 실행");
}

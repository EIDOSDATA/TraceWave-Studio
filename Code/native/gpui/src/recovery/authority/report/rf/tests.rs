//! @brief 응답 시점, 판정의 범위와 단계별 실행이 모두 다를 수 있는 화면을 검증한다.

use super::*;
use serde_json::json;

/// @brief 취소 접수 당시와 마지막 종료를 따로 읽는다.
#[test]
fn cancellation_retains_receipt_before_termination()
{
    let mut item = json!({"state":"cancel_requested", "action":"cancel", "response":{"status":"cancel_requested"},
        "jobs":[{"case_id":"dipole-1","phase":"solve","state":"cancelled","job_id":"실행"}]});
    assert!(summary(&item).contains("종료되지 않은"));
    item["state"] = json!("cancelled");
    let rows = overview(&item);
    assert!(summary(&item).contains("취소 확인"));
    assert_eq!(rows[1].2, "취소 요청 · 종료 대기");
    assert_eq!(rows[2].2, "취소 완료 · 단계 작업 1건 · 판정 0건");
    assert!(!rows.iter().any(|row| row.0.ends_with("-latest")));
    assert!(history(&item)[0].2.contains("취소"));
    assert_eq!(history(&item)[0].1.as_ref(), "dipole-1 · 해석");
}

/// @brief 과거 평가 키가 가리키는 보고서를 최근 비교와 별도로 명시한다.
#[test]
fn earlier_assessment_keeps_its_id_and_digest()
{
    let item = json!({"state":"recorded","action":"assess","name":"한글  검증",
        "response":{"status":"partial_evidence","report_id":"첫째","assessment_hash":"이전"},
        "case_count":9,"blocked_count":6,"reports":[
            {"report_id":"첫째","assessment_hash":"이전","independent_reference":"not_established",
                "mesh":"not_established","measurement":"unknown"},
            {"report_id":"둘째","assessment_hash":"현재","independent_reference":"within_preliminary_reference",
                "mesh":"observed_not_established","measurement":"unknown"}],
        "jobs":[{"case_id":"dipole-3","phase":"postprocess","state":"completed","job_id":"마지막"}]});
    let rows = overview(&item);
    assert_eq!(rows[0].2, "한글  검증");
    assert_eq!(rows[1].2, "판정 1 · 부분 근거 기록 · 독립 비교 미평가");
    assert_eq!(rows[3].2, "판정 2 · 초도 기준 이내");
    assert_eq!(rows[5].2, "첫째");
    assert_eq!(rows[6].2, "이전");
    let details = history(&item);
    assert!(details[0].2.contains("독립 비교 미평가"));
    assert_eq!(details[3].2, "독립 비교 초도 기준 이내 · 격자 변화 관찰 · 실측 미확립");
    assert_eq!(details[4].2, "둘째");
    assert_eq!(details[5].2, "현재");
    assert!(details[6].1.ends_with("재후처리"));
    assert!(details[6].2.contains("마지막"));
    assert!(details.iter().all(|(_, title, value)| !title.contains('/') && !value.contains('/')));
}

/// @brief 비교 한계를 새 기본값으로 채우지 않고 원문 그대로 읽는다.
#[test]
fn original_thresholds_do_not_use_current_defaults()
{
    let item = json!({"criteria":{"reference_directivity":1.6409, "dipole":{"maximum_pattern_error":0.0172,
        "relative_directivity_error":0.0, "efficiency_error":0.028}, "mesh_relative_change_acceptance":null},
        "action":"create","response":{"state":"plan"},"state":"plan"});
    let rows = criteria(&item);
    assert_eq!(rows[1].2, "1.6409 · 선형값");
    assert_eq!(rows[2].2, "패턴 최대 0.0172 · 지향성 상대 0.0 · 효율 절대 0.028");
    assert_eq!(rows[3].2, "미정");
    assert_eq!(overview(&item)[1].2, "캠페인 생성 · 계획 등록");
    assert_eq!(reference(&json!({"independent_reference":"requires_review"})), "재검토 필요");
    assert_eq!(reference(&Value::Null), "미기록");
}

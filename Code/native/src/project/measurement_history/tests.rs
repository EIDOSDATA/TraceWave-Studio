//! @brief 시안 47에서 새 비교를 수행하지 않고 당시 보고서의 표본·조건·계산 영수증을 조회한다.

use super::*;

/// @brief 1001점과 조건 60행의 페이지 경계에서 당시 차이·미확립 판정·불확도 상태를 그대로 읽는다.
#[test]
fn comparison_history_keeps_all_pages_and_original_assessments() -> Result<()>
{
    let points = (0..1001).map(|index|
    {
        json!({"frequency_hz":1e9 + f64::from(index)*1e6,"difference_ri":[0.125,-0.0625]})
    }).collect::<Vec<_>>();
    let conditions = (0..60).map(|index| json!({"field":format!("조건 {index}")})).collect::<Vec<_>>();
    let report = json!({
        "draft_time_utc":"2026-12-07T00:00:00Z","input":{"reason":"합성 측정 비교"},
        "source_revision":"00000000-0000-0000-0000-000000000001",
        "executions":[{"page":0},{"page":1},{"page":2},{"page":3},{"page":4}],"host_source":{},
        "comparison":{"points":points,"condition_differences":conditions,
            "measurement_context":{"physical_acceptance":"not_established","uncertainty_propagation":"not_performed"},
            "historical_assessments":{"left":"미정","right":"검토 필요"}}
    });
    let before = canonical_hash(&report)?;
    let saved = summary(json!({}), &report, Collection::Comparisons, Uuid::nil())?;
    assert_eq!(saved["executions"], report["executions"]);
    assert_eq!(saved["source_revision"], report["source_revision"]);
    assert_eq!(saved["comparison"]["measurement_context"], report["comparison"]["measurement_context"]);
    assert_eq!(saved["comparison"]["historical_assessments"], report["comparison"]["historical_assessments"]);
    assert!(saved["comparison"].get("points").is_none());
    assert!(saved["comparison"].get("condition_differences").is_none());

    let first = history_page(json!({}), &report, Collection::Comparisons, "points", 0, 201)?;
    assert_eq!(first["total"], 1001);
    assert_eq!(first["next_offset"], 201);
    assert_eq!(first["items"][0]["difference_ri"], json!([0.125,-0.0625]));
    let last = history_page(json!({}), &report, Collection::Comparisons, "points", 804, 201)?;
    assert_eq!(last["items"].as_array().unwrap().len(), 197);
    assert_eq!(last["items"][196]["frequency_hz"], 2e9);
    assert!(last["next_offset"].is_null());

    let conditions = history_page(json!({}), &report, Collection::Comparisons, "conditions", 0, 201)?;
    assert_eq!(conditions["total"], 60);
    assert_eq!(conditions["next_offset"], 32);
    let tail = history_page(json!({}), &report, Collection::Comparisons, "conditions", 56, 8)?;
    assert_eq!(tail["items"].as_array().unwrap().len(), 4);
    assert_eq!(tail["items"][3]["field"], "조건 59");
    assert!(tail["next_offset"].is_null());
    assert_eq!(canonical_hash(&report)?, before);
    Ok(())
}

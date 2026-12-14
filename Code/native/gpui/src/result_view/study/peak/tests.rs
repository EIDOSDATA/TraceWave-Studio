//! @brief 표 위치와 실제 수준 번호를 혼동하거나 미완료 실행을 열지 않는다.

use super::levels;
use serde_json::json;

/// @brief 세 수준 중 뒤의 두 실행만 비교한 판정과 저장 위치가 없는 판정을 구분한다.
#[test]
fn only_complete_runs_with_a_recorded_peak_have_a_target()
{
    let mut report = json!({"cases":[{},
        {"phase":"done","result_id":"393874f0-eda9-43a6-a51b-5002e63d7fdb"},
        {"phase":"done","result_id":"dc73a065-7fa8-40d9-9b8a-8144bc7da59b"}]});
    let pair = json!({"left":1,"right":2,"port":{"metrics":{
        "worst_s11_frequency_hz":4e9,"max_s11_complex_delta":0.02}}});
    assert_eq!(levels(&report, &pair).as_deref(), Some("수준 2–3"));
    report["specification"] = json!({"field_adaptive":{}});
    assert_eq!(levels(&report, &pair), None);
    let pair = json!({"left":1,"right":2,"worst_frequency_hz":4e9,"max_s11_complex_delta":0.02});
    assert!(levels(&report, &pair).is_some());
    report["cases"][2]["phase"] = json!("solve");
    assert_eq!(levels(&report, &pair), None);
}

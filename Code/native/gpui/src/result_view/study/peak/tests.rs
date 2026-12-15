//! @brief 표 위치와 실제 수준 번호를 혼동하거나 미완료 실행을 열지 않는다.

use super::{levels, navigation::neighbors};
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

/// @brief 판정 행의 번호가 실제 수준 번호와 달라도 두 쌍이 공유하는 수준으로 연결한다.
#[test]
fn movement_follows_the_stored_levels_and_stops_at_both_edges()
{
    let cases = (0..5).map(|_| json!({"phase":"done", "result_id":uuid::Uuid::new_v4()})).collect::<Vec<_>>();
    let pairs = (1..4).map(|left| json!({"left":left, "right":left+1, "port":{"metrics":{
        "worst_s11_frequency_hz":2.4e9, "max_s11_complex_delta":0.04}}})).collect::<Vec<_>>();
    let mut report = json!({"cases":cases, "assessment":{"comparisons":pairs}});
    assert_eq!(neighbors(&report, 0), [None, Some(1)]);
    assert_eq!(neighbors(&report, 1), [Some(0), Some(2)]);
    assert_eq!(neighbors(&report, 2), [Some(1), None]);
    assert_eq!(neighbors(&report, 3), [None, None]);
    assert_eq!(neighbors(&report, usize::MAX), [None, None]);
    report["cases"][4]["phase"] = json!("solve");
    assert_eq!(neighbors(&report, 1), [Some(0), None]);
    report["assessment"]["comparisons"][1]["port"] = json!(null);
    assert_eq!(neighbors(&report, 0), [None, None]);
}

/// @brief 미게시 연구와 한 쌍뿐인 적응 연구, 공통 수준이 빠진 두 판정에는 전환 명령을 만들지 않는다.
#[test]
fn adaptive_navigation_requires_an_adjacent_published_pair()
{
    let cases = (0..4).map(|_| json!({"phase":"done", "result_id":uuid::Uuid::new_v4()})).collect::<Vec<_>>();
    let mut report = json!({"cases":cases, "specification":{"field_adaptive":{}}});
    assert_eq!(neighbors(&report, 0), [None, None]);
    let pair = |left: usize| json!({"left":left, "right":left+1, "worst_frequency_hz":3.75e9,
        "max_s11_complex_delta":0.08});
    report["assessment"] = json!({"comparisons":[pair(0)]});
    assert_eq!(neighbors(&report, 0), [None, None]);
    report["assessment"]["comparisons"] = json!([pair(0), pair(2)]);
    assert_eq!(neighbors(&report, 0), [None, None]);
    assert_eq!(neighbors(&report, 1), [None, None]);
    report["assessment"]["comparisons"] = json!([pair(0), pair(1)]);
    assert_eq!(neighbors(&report, 0), [None, Some(1)]);
    assert_eq!(neighbors(&report, 1), [Some(0), None]);
}

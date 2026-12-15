//! @brief 대역 목표를 채택한 이후의 한계 변경과 누락 상태를 구별한다.

use super::{Limit, links};
use serde_json::{Value, json};

/// @brief S11 앞에 다른 지표가 있는 채택 목표를 구성한다.
fn target() -> Value
{
    json!({"id":"goal","revision_id":"old","name":"주 대역","physical_mode":"radiating_rf",
        "criteria":[{"metric":"total_efficiency","operator":"ge","limit":{"value":0.5,"unit":"1"}},
            {"metric":"s11_db","operator":"le","limit":{"value":-10.0,"unit":"dB","status":"user_entered"}}]})
}

/// @brief 이름과 도체가 유지된 상태에서 S11 한계만 달라져도 두 조건을 보여 준다.
#[test]
fn same_name_does_not_hide_changed_limit()
{
    let original = target();
    let item = json!({"target_snapshots":[original]});
    let mut updated = original.clone();
    updated["revision_id"] = json!("new");
    updated["criteria"][1]["limit"]["value"] = json!(-12.00000001);
    let result = links(&item, &json!({"targets":[updated]}));
    let comparison = result[0].comparison.as_ref().unwrap();
    assert_eq!(comparison.name, "주 대역");
    assert_eq!(comparison.limits, "S11 한계 · 채택 당시 −10 dB 이하 · 현재 −12.00000001 dB 이하");
    assert!(comparison.changed);
    assert!(result[0].detail.contains("old"));
    assert!(result[0].detail.contains("new"));
    assert_eq!(item["target_snapshots"][0], original);
}

/// @brief 개정과 이름, 수치의 출처만 바뀐 경우에는 같은 한계가 유지된다.
#[test]
fn limit_is_independent_of_name_revision_and_input_status()
{
    let mut current = target();
    current["name"] = json!("새 이름");
    current["revision_id"] = json!("new");
    current["criteria"][1]["limit"]["status"] = json!("estimated");
    let result = links(&json!({"target_snapshots":[target()]}), &json!({"targets":[current]}));
    let comparison = result[0].comparison.as_ref().unwrap();
    assert!(!comparison.changed);
    assert!(comparison.limits.contains("S11 한계 유지"));
    assert!(result[0].detail.contains("새 이름"));
}

/// @brief 수치 0과 미정, 지정 안 함, 목표 자체가 없는 경우가 서로 다른 안내를 갖는다.
#[test]
fn distinguishes_zero_missing_unspecified_and_deleted()
{
    let item = json!({"target_snapshots":[target()]});
    let mut current = target();
    current["criteria"][1]["limit"] = json!({"value":0.0,"unit":"dB","status":"source_default"});
    assert_eq!(Limit::read(&current).label(), "0 dB 이하");
    current["criteria"][1]["limit"] = json!({"value":null,"unit":"dB","status":"missing"});
    assert_eq!(Limit::read(&current).label(), "미정");
    current["criteria"].as_array_mut().unwrap().pop();
    assert_eq!(Limit::read(&current).label(), "지정 안 함");
    current["id"] = json!("other");
    let result = links(&item, &json!({"targets":[current]}));
    assert!(result[0].comparison.as_ref().unwrap().limits.contains("현재 목표 없음"));
}

/// @brief 허용되지 않는 연산자나 단위, 값 및 중복 기준은 실제 한계로 사용하지 않는다.
#[test]
fn ambiguous_or_malformed_limits_are_not_comparable()
{
    let original = target();
    for (key, invalid) in [("unit", json!("1")), ("status", json!("missing")),
        ("value", json!(0.1)), ("value", Value::Null)]
    {
        let mut changed = original.clone();
        changed["criteria"][1]["limit"][key] = invalid;
        assert_eq!(Limit::read(&changed), Limit::Unavailable);
    }
    let mut changed = original.clone();
    changed["criteria"][1]["operator"] = json!("ge");
    assert_eq!(Limit::read(&changed).label(), "확인 불가");
    changed["criteria"][1] = original["criteria"][1].clone();
    changed["criteria"][0] = original["criteria"][1].clone();
    assert_eq!(Limit::read(&changed), Limit::Unavailable);
    let result = links(&json!({"target_snapshots":[original]}), &json!({"targets":[original,original]}));
    assert!(result[0].comparison.is_none());
    assert!(result[0].detail.contains("식별자 중복"));
}

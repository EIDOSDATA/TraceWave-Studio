//! @brief 설계 규칙 검사와 연구 후보 검사가 동일한 원본에서 같은 판정과 진단을 내리는지 대조한다.

use super::TargetChecks;
use crate::project::design_validation::check_rules;
use serde_json::{Value, json};
use uuid::Uuid;

/// @brief 같은 표시값으로 반올림되는 서로 다른 SI 값도 엄격히 구분한다.
#[test]
fn sweep_and_direct_checks_agree_at_floating_point_boundaries()
{
    let target = Uuid::from_u128(2310);
    let parameter = Uuid::from_u128(2311);
    let mut document: Value = serde_json::from_slice(
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/initial.json"))).unwrap();
    let unused = json!({
        "value_si":null, "dimension":"length", "display_unit":"mm", "status":"not_applicable", "source_refs":[]
    });
    let length = |value: f64| json!({
        "value_si":value, "dimension":"length", "display_unit":"um", "status":"user_entered", "source_refs":["설계 원문"]
    });
    let revision: Uuid = serde_json::from_value(document["revision_id"].clone()).unwrap();
    let selected = json!([target]);
    let request = json!({"inclusion":"em", "target_ids":selected, "manufacturing_profile_id":null});
    let lower: f64 = 17e-6;
    let higher = lower.next_up();
    assert_eq!(lower / 0.001, higher / 0.001);
    for (actual, limit, violation) in [
        (9e-6, 9e-6, None),
        (lower, higher, Some("parameter_minimum")),
        (higher, lower, Some("parameter_maximum")),
    ]
    {
        document["parameters"][parameter.to_string()] = json!({"name":"너비","id":parameter,"quantity":length(actual)});
        let bound = json!({
            "parameter_id":parameter,"minimum":length(limit),"maximum":length(limit),"integer":false,"source_refs":[]
        });
        document["targets"] = json!([{
            "id":target, "name":"제약 대조", "revision_id":Uuid::new_v4(),
            "constraints":{
                "board_width_max":unused,"board_height_max":unused,"board_diameter_max":unused,
                "board_thickness_max":unused,"parameter_bounds":[bound],"source_refs":[],"manufacturing_profile_id":null
            }
        }]);
        let report = check_rules(&document, &request).unwrap();
        let diagnostics = TargetChecks::inspect(&document, &selected).unwrap().diagnostics(revision).unwrap();
        assert_eq!(diagnostics.len(), usize::from(violation.is_some()));
        let mut relevant = 0;
        for row in report["checks"].as_array().unwrap()
        {
            let rule = row["rule"].as_str().unwrap();
            if !matches!(rule, "parameter_minimum" | "parameter_maximum")
            {
                continue;
            }
            relevant += 1;
            if Some(rule) == violation
            {
                assert_eq!(row["status"], "failed");
                assert_eq!(diagnostics[0]["details"], *row);
            }
            else
            {
                assert_eq!(row["status"], "passed");
            }
        }
        assert_eq!(relevant, 2);
    }
}

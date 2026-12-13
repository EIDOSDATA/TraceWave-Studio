//! @brief 과거 보고서의 값은 열람하되 현재 값과 다른 대상의 편집이나 도체 이동은 차단한다.

use super::{Selection, Uuid};
use serde_json::json;

/// @brief 이전 개정과 미저장 입력에서는 문제 바로가기를 허용하지 않는다.
#[test]
fn parameter_actions_require_saved_revision_and_exact_selection()
{
    let target = Uuid::from_u128(2301);
    let parameter = Uuid::from_u128(2302);
    let saved = Uuid::from_u128(2303);
    let previous = Uuid::from_u128(2304);
    let mut input = json!({"target_id":target,"selection":{"id":parameter},"revision_id":saved});
    let mut report = json!({"scope":{"target_ids":[target]},"revision_id":previous});
    let earlier = Selection::read(&input, &report).unwrap();
    assert!(!earlier.actionable(&input, None));
    report["revision_id"] = json!(saved);
    let current = Selection::read(&input, &report).unwrap();
    assert_ne!(earlier, current);
    assert!(current.actionable(&input, None));
    assert!(!current.actionable(&input, Some(Uuid::new_v4())));
    input["selection"]["id"] = json!(Uuid::new_v4());
    assert_ne!(Selection::read(&input, &report), Some(current));
    input["target_id"] = json!(Uuid::new_v4());
    assert_eq!(Selection::read(&input, &report), None);
}

/// @brief 같은 변수에 대한 다른 목표의 검사, 다른 변수의 검사와 중복 문제를 배제한다.
#[test]
fn parameter_checks_keep_target_order_and_fill_missing_rows_from_issues()
{
    let target = Uuid::from_u128(2301);
    let parameter = Uuid::from_u128(2302);
    let other = Uuid::from_u128(2310);
    let revision = Uuid::from_u128(2303);
    let report = json!({
        "checks":[
            {"rule":"parameter_minimum","object_ids":[other,parameter],"status":"failed"},
            {"rule":"parameter_minimum","object_ids":[target,other],"status":"failed"},
            {"rule":"parameter_maximum","object_ids":[target,parameter],"status":"not_evaluated"},
            {"rule":"parameter_minimum","object_ids":[target,parameter],"status":"passed"}
        ],
        "issues":[
            {"rule":"parameter_minimum","object_ids":[target,parameter],"status":"failed"},
            {"rule":"parameter_integer","object_ids":[target,parameter],"status":"failed"}
        ]
    });
    let selection = Selection
    {
        target,
        parameter,
        revision,
    };
    let checks = selection.checks(&report);
    assert_eq!(checks.len(), 3);
    assert_eq!(checks[0].1["status"], "passed");
    assert_eq!(checks[1].1["status"], "not_evaluated");
    assert_eq!(checks[2].1["status"], "failed");
}

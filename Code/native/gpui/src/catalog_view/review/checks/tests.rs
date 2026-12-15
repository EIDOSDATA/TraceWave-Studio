//! @brief 초안 채택과 용도별 검사, 실제로 수정할 수 있는 층의 대응을 검증한다.

use super::{Checks, Field};
use super::super::review_status;
use serde_json::{Value, json};
use uuid::Uuid;

/// @brief 검사 누락과 서로 맞지 않는 판정은 진단 0건으로 간주하지 않는다.
#[test]
fn unknown_or_inconsistent_inputs_do_not_imply_success()
{
    for report in [Value::Null, json!({}), json!({"input_status":"valid","diagnostic_count":1}),
        json!({"input_status":"incomplete","diagnostic_count":0}), json!({"input_status":"valid"})]
    {
        let candidate = json!({"can_apply":true,"input_checks":{"em":report}});
        let checks = Checks::read(&candidate);
        assert_eq!(checks.summary, "형상 미확인 · STEP 미확인 · 전자기 미확인");
        assert!(checks.first_edit().is_none());
    }
}

/// @brief 채택이 허용된 후보에도 전자기 진단이 남으며 검사 완료로 초안의 차단을 해제하지 않는다.
#[test]
fn adoption_and_input_checks_are_independent()
{
    let checked = json!({"input_status":"valid","diagnostic_count":0});
    let mut candidate = json!({
        "can_apply":true, "issues":[{"severity":"warning"}],
        "input_checks":{"geometry":checked,"step":checked,"em":{"input_status":"incomplete","diagnostic_count":19,
            "diagnostics":[{"message_ko":"대역을 확인하세요.","field_paths":["ports"]}],"diagnostics_truncated":true}}
    });
    let checks = Checks::read(&candidate);
    assert_eq!(checks.summary, "형상 확인 · STEP 확인 · 전자기 미비 19건");
    assert_eq!(checks.remaining, ["전자기 입력 진단 19건 중 1건 표시"]);
    assert_eq!(checks.details[0].text, "전자기 · 급전 · 대역을 확인하세요.");
    assert_eq!(review_status(&candidate), "채택 가능 · 차단 0건 · 경고 1건");
    candidate["can_apply"] = json!(false);
    candidate["issues"] = json!([{"severity":"blocker"}]);
    candidate["input_checks"]["em"] = checked;
    let checks = Checks::read(&candidate);
    assert_eq!(checks.summary, "형상 확인 · STEP 확인 · 전자기 확인");
    assert!(checks.details.is_empty());
    assert_eq!(review_status(&candidate), "채택 보류 · 차단 1건 · 경고 0건");
}

/// @brief 두께가 미정인 층과 재료 지정이 필요한 층은 이름이 같더라도 ID로 구분한다.
#[test]
fn review_prefers_missing_thickness_then_rechecks_material()
{
    let a = Uuid::from_u128(10);
    let b = Uuid::from_u128(11);
    let mut candidate = json!({
        "candidate_layers":[{"id":a,"name":"동박"},{"id":b,"name":"동박"}],
        "input_checks":{"em":{"input_status":"incomplete","diagnostic_count":3,"diagnostics":[
            {"details":{"field_path":format!("stackup.{a}.material_id")}},
            {"field_paths":[format!("stackup.{a}.z_min")]},
            {"field_paths":[format!("stackup.{b}.thickness")]}
        ]}}
    });
    let checks = Checks::read(&candidate);
    assert_eq!(checks.first_edit(), Some((1, Field::Thickness)));
    assert!(checks.missing(0, Field::Material));
    assert!(!checks.missing(1, Field::Material));
    assert!(checks.details[1].text.contains("동박 시작 높이"));
    let report = &mut candidate["input_checks"]["em"];
    report["diagnostics"].as_array_mut().unwrap().truncate(1);
    report["diagnostic_count"] = json!(1);
    assert_eq!(Checks::read(&candidate).first_edit(), Some((0, Field::Material)));
}

/// @brief 잘못된 경로와 중복 ID에는 편집 단추를 만들지 않는다.
#[test]
fn invalid_paths_never_guess_a_layer()
{
    let id = Uuid::from_u128(1);
    let candidate = json!({
        "candidate_layers":[{"id":id},{"id":id}],
        "input_checks":{"step":{"input_status":"incomplete","diagnostic_count":4,"diagnostics":[
            {"field_paths":[format!("stackup.{id}.material_id")]},
            {"field_paths":[format!("stackup.{id}.thickness.value_si")]},
            {"field_paths":["stackup.두께.thickness"]},
            {"field_paths":[format!("stackup.{}.thickness", Uuid::nil())]}
        ]}}
    });
    let checks = Checks::read(&candidate);
    assert!(checks.first_edit().is_none());
    assert_eq!(checks.details.len(), 4);
}

/// @brief 단면과 표에 미정 재료를 같은 위치에 표시하고 보완 후에는 후보의 이름만 읽는다.
#[test]
fn layer_material_uses_only_the_matching_candidate()
{
    let layer = Uuid::from_u128(17);
    let material = Uuid::from_u128(33);
    let mut candidate = json!({
        "candidate_layers":[{"id":layer,"material_id":null}],
        "candidate":{"materials":[{"id":layer,"name":"다른 재료"},{"id":material,"name":"지정한 재료"}]},
        "input_checks":{"em":{"input_status":"incomplete","diagnostic_count":1,
            "diagnostics":[{"field_paths":[format!("stackup.{layer}.material_id")]}]}}
    });
    let name = |value: &Value| super::super::diagnostics::material_name(value, &value["candidate_layers"][0]).map(str::to_owned);
    assert!(Checks::read(&candidate).needs_material(0));
    assert_eq!(name(&candidate), None);
    candidate["candidate_layers"][0]["material_id"] = json!(material);
    candidate["input_checks"]["em"] = json!({"input_status":"valid","diagnostic_count":0});
    assert!(!Checks::read(&candidate).needs_material(0));
    assert_eq!(name(&candidate).as_deref(), Some("지정한 재료"));
}

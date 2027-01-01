//! @brief 문헌별 허용 입력, 출처 표시 및 오류 복귀 위치를 고정한다.

use super::{correction::{Correction, correction}, issue_text, location, source::input_text, target_key};
use serde_json::json;

/// @brief 첫 카드가 명시 형상이어도 G001의 마지막 초기식까지 서로 다른 정지점을 가진다.
#[test]
fn method_focus_covers_explicit_dimensions_and_the_longest_recipe_list()
{
    let explicit = json!({"template_id":"builtin.explicit_arc"});
    let seed = json!({"seed_recipes":[{}, {}, {}, {}]});
    assert_eq!(super::method_count(std::slice::from_ref(&explicit)), 2);
    assert_eq!(super::method_count(&[explicit, seed, json!({"seed_recipes":[]})]), 5);
}

/// @brief 문헌 카드에는 명시 기하 카드의 목표 자동 계산 명령을 노출하지 않는다.
#[test]
fn target_length_is_limited_to_the_two_explicit_cards()
{
    assert_eq!(target_key(&json!({"template_id":"builtin.explicit_arc"})), Some("radius"));
    assert_eq!(target_key(&json!({"template_id":"builtin.explicit_planar_ifa"})), Some("radiator_length"));
    for id in ["literature.g031_pca20006_arc", "literature.g001_nwp008_monopole",
        "literature.g008_an1088_ifa_62mil", "literature.g009_an1088_ifa_08mm"]
    {
        assert_eq!(target_key(&json!({"template_id":id})), None);
    }
}

/// @brief 미연결 단추를 건너뛰고 이미 연결한 목표의 위치와 빈 목록을 구별한다.
#[test]
fn target_diagnosis_keeps_the_selected_revision()
{
    let card = json!({"template_id":"builtin.explicit_planar_ifa"});
    assert_eq!(correction(&card, true, None, 6, "target_refs"), Some(Correction::Target(0)));
    assert_eq!(correction(&card, true, Some(5), 6, "target_refs"), Some(Correction::Target(5)));
    assert_eq!(correction(&card, false, Some(1), 6, "target_refs"), Some(Correction::Target(1)));
    assert_eq!(correction(&card, true, None, 0, "target_refs"), None);
    assert_eq!(correction(&card, true, None, 6, "binding.layer_id"), None);
}

/// @brief 직접 입력 반지름과 다른 카드의 오류는 목표 원호의 전개각으로 옮기지 않는다.
#[test]
fn only_calculated_arc_radius_returns_to_sweep()
{
    let card = json!({"template_id":"builtin.explicit_arc"});
    let path = "explicit_inputs.radius";
    assert_eq!(correction(&card, true, Some(0), 1, path), Some(Correction::Sweep));
    assert_eq!(correction(&card, false, Some(0), 1, path), None);
    assert_eq!(correction(&card, true, Some(0), 1, "explicit_inputs.width"), None);
    assert_eq!(correction(&json!({}), true, Some(0), 1, path), None);
}

/// @brief 원문과 편집값이 같아도 직접 입력으로 표시하고 계산 대기 중에는 이전 값을 사용하지 않는다.
#[test]
fn pending_calculation_keeps_explicit_text_and_original_values_separate()
{
    let card = json!({"reference_inputs":{"length":{"display_value":"23"}}});
    let field = json!({"key":"length","display_unit":"mm"});
    let checked = json!({"inputs":{"length":{"value_si":0.022943300357142856}}});
    let seed = json!({"source":"initial_estimate"});
    assert_eq!(input_text(&card, &field, &json!({"source":"card"}), None), "원문 23 mm");
    assert_eq!(input_text(&card, &field, &json!({"value":"23.00"}), None), "직접 입력 23.00 mm");
    assert_eq!(input_text(&card, &field, &seed, None), "계산 대기");
    assert_eq!(input_text(&card, &field, &seed, Some(&checked)), "추정 22.9433004 mm");
}

/// @brief 고정된 G001 필드 번호에 의존하지 않고 연결 오류와 가정 누락을 원문 항목으로 안내한다.
#[test]
fn input_errors_resolve_the_selected_card_field()
{
    let mut card = json!({"input_fields":[{"key":"offset_x","label":"배치 이동 X"},
        {"key":"feed_end_x","label":"stub 끝 X"}],"seed_recipes":[]});
    assert_eq!(location(&card, "explicit_inputs.feed_end_x.value"), Some((1, "stub 끝 X")));
    assert_eq!(location(&card, "seed.assumption"), None);
    let issue = json!({"code":"E_GEOMETRY","message":"접속 확인","details":{"field_path":"explicit_inputs.feed_end_x"}});
    assert_eq!(issue_text(&card, &issue, true), "stub 끝 X · E_GEOMETRY · 접속 확인");
    card["seed_recipes"] = json!([{"id":"ideal_quarter_wave"}]);
    assert_eq!(location(&card, "seed.frequency"), Some((2, "초기식 주파수")));
    assert_eq!(location(&card, "seed.assumption"), Some((3, "사용자 가정과 적용 사유")));
}

/// @brief 필수 도체층 누락과 기판에 도체층이 없는 경우에는 실행할 수 있는 조치만 안내한다.
#[test]
fn missing_layer_points_to_an_available_action()
{
    let issue = json!({"code":"E_SCHEMA","message":"정규 UUID 문자열이 필요합니다.",
        "details":{"field_path":"binding.layer_id"}});
    let card = json!({});
    assert_eq!(issue_text(&card, &issue, true), "E_SCHEMA · 배치할 도체층을 선택하십시오.");
    assert_eq!(issue_text(&card, &issue, false), "E_SCHEMA · 기판에 도체층을 먼저 지정하십시오.");
}

/// @brief 같은 코드의 치수 오류나 층 개정 충돌을 단순 선택 누락으로 오인하지 않는다.
#[test]
fn layer_guidance_preserves_other_diagnostics()
{
    let card = json!({"input_fields":[{"key":"offset_x","label":"이동 X"}]});
    let input = json!({"code":"E_SCHEMA","message":"수량 확인","details":{"field_path":"explicit_inputs.offset_x"}});
    let layer = json!({"code":"E_CONFLICT","message":"개정 확인","details":{"field_path":"binding.layer_id"}});
    assert_eq!(issue_text(&card, &input, true), "이동 X · E_SCHEMA · 수량 확인");
    assert_eq!(issue_text(&card, &layer, true), "도체층 · E_CONFLICT · 개정 확인");
}

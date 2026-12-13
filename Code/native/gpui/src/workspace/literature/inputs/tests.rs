//! @brief 문헌별 허용 입력, 출처 표시 및 오류 복귀 위치를 고정한다.

use super::{issue_text, location, source::input_text, target_key};
use serde_json::json;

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
    assert_eq!(issue_text(&card, &issue), "stub 끝 X · E_GEOMETRY · 접속 확인");
    card["seed_recipes"] = json!([{"id":"ideal_quarter_wave"}]);
    assert_eq!(location(&card, "seed.frequency"), Some((2, "초기식 주파수")));
    assert_eq!(location(&card, "seed.assumption"), Some((3, "사용자 가정과 적용 사유")));
}

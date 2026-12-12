//! @brief G001의 단위 환산, 표시 가능 범위와 원문 보정 조건을 독립적으로 확인한다.

use super::{MONOPOLE, normalize, parse_number};
use crate::project::template::lookup;
use serde_json::{Value, json};

mod recorded;

/// @brief 초기식이 계산하도록 길이를 비워 두고 선폭만 원문에서 선택한다.
fn inputs() -> Value
{
    json!({"offset_x":{"value":"10", "unit":"mm"}, "offset_y":{"value":"10", "unit":"mm"},
        "length":{"source":"initial_estimate"}, "width":{"source":"card"}})
}

/// @brief SI 계산은 유한하나 mm 표기는 무한하거나 배치점과 끝점을 구별할 수 없는 요청을 거절한다.
#[test]
fn finite_seed_does_not_guarantee_a_representable_length()
{
    let card = lookup(&json!(MONOPOLE), &json!("0.1")).unwrap();
    let long = super::C0 / 2e-300 / 4.0;
    assert!(long.is_finite() && !(long * 1000.0).is_finite());
    let short = super::C0 / 1e308 / 4.0;
    assert!(short > 0.0 && 0.01 + short == 0.01);
    for (value, code) in [("2e-300", "E_UNIT"), ("1e308", "E_GEOMETRY")]
    {
        let seed = json!({"recipe_id":"ideal_quarter_wave", "frequency":{"value":value, "unit":"Hz"},
            "assumption":"자유공간의 시작 길이"});
        let issue = normalize(card, &inputs(), "initial_estimate", &seed, &[]).unwrap_err();
        assert_eq!(issue.code, code);
        assert_eq!(issue.details["field_path"], "seed.frequency");
    }
}

/// @brief 표시 문자열에서 사라진 작은 좌표를 실제 영점으로 오인하지 않는다.
#[test]
fn displayed_coordinates_keep_zero_distinct_from_decimal_underflow()
{
    assert_eq!(parse_number("0.0e-500"), Some(0.0));
    assert_eq!(parse_number("2_450_000_000"), Some(2.45e9));
    assert_eq!(parse_number("1e-400"), None);
    assert_eq!(parse_number("-1e-400"), None);
    assert_eq!(parse_number("2__450"), None);
    let card = lookup(&json!(MONOPOLE), &json!("0.1")).unwrap();
    let mut requested = inputs();
    requested["offset_y"]["value"] = json!("-1e-400");
    let seed = json!({"recipe_id":"nwp008_trim20", "frequency":{"value":"2450", "unit":"MHz"},
        "assumption":"원문 조건"});
    let issue = normalize(card, &requested, "initial_estimate", &seed, &[]).unwrap_err();
    assert_eq!(issue.code, "E_UNIT");
    assert_eq!(issue.details["field_path"], "explicit_inputs.offset_y");
}

/// @brief 원문 보정 세 가지는 사용자 가정과 원문 주파수·선폭 및 계산 길이 선택이 모두 필요하다.
#[test]
fn every_corrected_recipe_checks_its_own_source_scope()
{
    let card = lookup(&json!(MONOPOLE), &json!("0.1")).unwrap();
    for recipe in ["nwp008_base", "nwp008_trim20", "nwp008_trim30"]
    {
        let seed = json!({"recipe_id":recipe, "frequency":{"value":"2.45", "unit":"GHz"},
            "assumption":"문헌의 기판 조건만 가정"});
        for (field, value, code, path) in [
            ("assumption", json!("  "), "E_SCHEMA", "seed.assumption"),
            ("frequency", json!({"value":"2.5", "unit":"GHz"}), "E_UNSUPPORTED", "seed.frequency"),
            ("width", json!({"value":"1.6", "unit":"mm"}), "E_UNSUPPORTED", "explicit_inputs.width"),
            ("length", json!({"value":"23", "unit":"mm"}), "E_SCHEMA", "explicit_inputs.length"),
        ]
        {
            let mut requested = inputs();
            let mut edited = seed.clone();
            if edited.get(field).is_some()
            {
                edited[field] = value;
            }
            else
            {
                requested[field] = value;
            }
            let issue = normalize(card, &requested, "initial_estimate", &edited, &[]).unwrap_err();
            assert_eq!(issue.code, code, "{recipe}");
            assert_eq!(issue.details["field_path"], path, "{recipe}");
        }
    }
}

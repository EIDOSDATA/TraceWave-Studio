//! @brief 승인 비교에서 후보 식별자, 포트 대응, 공통 주파수와 페이지 초점 규칙을 검증한다.

use super::{candidate::matches_context, controls::{channel_name, page_target, port_order}, difference_text};
use super::summary::{counts, reference};
use serde_json::{Value, json};

/// @brief 해시가 같은 다른 후보도 연구와 순번이 다르면 검토 대상으로 바꿀 수 없다.
#[test]
fn adoption_requires_the_original_study_candidate_and_both_digests()
{
    let slot = json!({"source":{"kind":"sweep","study_id":"aa62f046-fe98-430c-b841-9c16c089c5d4","index":2},
        "pin":{"identity_hash":"fixed","dataset_sha256":"network"}});
    let context = json!({"source":slot["source"],"study_id":slot["source"]["study_id"],"index":2,
        "source_pin":slot["pin"],"eligibility":{"can_select":true}});
    assert!(matches_context(&slot, &context));
    for path in ["/study_id", "/index", "/source/kind", "/source/study_id", "/source/index",
        "/source_pin/identity_hash", "/source_pin/dataset_sha256", "/eligibility/can_select"]
    {
        let mut other = context.clone();
        *other.pointer_mut(path).unwrap() = Value::Null;
        assert!(!matches_context(&slot, &other), "{path}");
    }
    let mut other = slot.clone();
    other["source"]["index"] = json!(0);
    assert!(!matches_context(&other, &context));
}

/// @brief 이름이나 식별자가 없는 이전 자료도 포트 순열에 중복이 생기지 않는다.
#[test]
fn port_mapping_never_assigns_one_right_port_twice()
{
    let ports = [json!("out"), json!("in")];
    let reverse = [json!("in"), json!("out")];
    let unnamed = [Value::Null, Value::Null];
    let duplicate = [json!("in"), json!("in")];
    assert_eq!(port_order(&ports, &reverse), [1, 0]);
    assert_eq!(port_order(&unnamed, &unnamed), [0, 1]);
    assert_eq!(port_order(&duplicate, &reverse), [0, 1]);
    assert_eq!(port_order(&ports, &duplicate), [0, 1]);
    assert!(port_order(&ports, &reverse[..1]).is_empty());
}

/// @brief S21의 기준면은 출력과 입력 순서에 맞춰 바뀌고 11번 포트와 1번 포트를 구별한다.
#[test]
fn channel_and_reference_planes_follow_the_port_order()
{
    let descriptor = json!({"port_names":["입구","출구"],"reference_planes":["x=5 mm","x=25 mm"]});
    assert_eq!(channel_name("S", [1, 0]), "S21");
    assert_eq!(channel_name("S", [10, 0]), "S(11, 1)");
    assert_eq!(channel_name("S", [0, 10]), "S(1, 11)");
    assert_eq!(reference(&descriptor, [1, 0]), "출력 2 · 출구 / x=25 mm\n입력 1 · 입구 / x=5 mm");
    assert_eq!(reference(&descriptor, [0, 1]), "출력 1 · 입구 / x=5 mm\n입력 2 · 출구 / x=25 mm");
}

/// @brief 주파수 공통 수와 기준면 불일치에 따른 복소 차이 수를 별도로 집계한다.
#[test]
fn common_frequency_does_not_imply_a_comparable_sample()
{
    let mut rows = vec![json!({"right_index":null,"status":"missing"}); 8];
    for index in [0, 3, 6]
    {
        rows[index] = json!({"right_index":index,"status":"comparable"});
    }
    assert_eq!(counts(&rows), [3, 3]);
    rows.fill(json!({"right_index":0,"status":"not_comparable"}));
    assert_eq!(counts(&rows), [8, 0]);
    assert_eq!(difference_text(&Value::Null), "미정");
    assert_eq!(difference_text(&json!([0.128523157,-0.0616932054])), "1.28523157e-1 -6.16932054e-2j");
}

/// @brief 31개 주파수와 16개 조건의 페이지 끝에서 사라진 버튼으로 초점을 보내지 않는다.
#[test]
fn page_boundaries_restore_a_visible_button()
{
    let first = json!({"offset":0,"next_offset":8});
    let middle = json!({"offset":8,"next_offset":16});
    let last = json!({"offset":24,"next_offset":null});
    assert_eq!(page_target(&first, 0), Some(1));
    assert_eq!(page_target(&middle, 0), Some(0));
    assert_eq!(page_target(&middle, 1), Some(1));
    assert_eq!(page_target(&last, 1), Some(0));
    assert_eq!(page_target(&json!({"offset":8,"next_offset":null}), 1), Some(0));
    assert_eq!(page_target(&json!({"offset":0,"next_offset":null}), 1), None);
    assert_eq!(page_target(&Value::Null, 0), None);
}

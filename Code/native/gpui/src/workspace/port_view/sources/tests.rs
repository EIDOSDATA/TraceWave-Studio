//! @brief 급전 식별자, 최초 채택 수치, 표본 선택과 미정 상태를 별도로 검증한다.

use super::{Uuid, Value, adoption, assignment, samples, table};
use serde_json::json;

/// @brief 설계 저항, 결과의 Z0와 기준면은 따로 읽고 선택 포트의 상한만 포함 경계로 쓴다.
#[test]
fn saved_limits_and_resistance_stay_independent_of_selected_z0()
{
    use super::band::{Position, position};

    let first = json!({"validity_hz":{"min":1e9,"max":4e9},"reference_plane":"x=5.0 mm"});
    let second = json!({"validity_hz":{"min":1.25e9,"max":3.74e9},"reference_plane":"P2 검수 기준면 x=25 mm",
        "fields":[{"key":"resistance.value","value":"82.5"},{"key":"resistance.unit","value":"ohm"}]});
    let result = json!({"reference_planes":["x=5.0 mm","x=25.0 mm"],"z0_ohm":[[50,0],[75,0]]});
    assert_eq!(super::quantity_value(&second, "resistance"), "82.5 ohm");
    assert_eq!(samples::impedance(&result["z0_ohm"][1]), "75 Ω");
    assert_eq!(samples::impedance(&result["z0_ohm"][0]), "50 Ω");
    assert_eq!(table::plane_state(&first["reference_plane"], &result["reference_planes"][0]), "기준면 원문 동일");
    assert_eq!(table::plane_state(&second["reference_plane"], &result["reference_planes"][1]), "기준면 원문 다름");
    assert_eq!([3.72e9, 3.74e9, 3.76e9].map(|hz| position(&second, hz)),
        [Position::Inside, Position::Inside, Position::Above]);
    assert_eq!(position(&first, 4e9), Position::Inside);
    assert_eq!(position(&second, 4e9), Position::Above);
}

/// @brief 교정 원문은 실측 대조에 한정하며 포트 설계와 수치 해석의 전제 조건으로 안내하지 않는다.
#[test]
fn measurement_records_are_required_only_for_the_physical_comparison()
{
    assert!(super::DESIGN_POLICY.contains("설계와 해석에는 계측기 연결이 필요 없습니다"));
    assert!(super::MEASUREMENT_EVIDENCE.contains("실측 자료와 대조할 때만"));
    assert!(super::MEASUREMENT_EVIDENCE.contains("동일 시료의 실장 정보와 교정 기록"));
    assert!(super::MEASUREMENT_EVIDENCE.contains("측정 기준면"));
}

/// @brief 두 번째 급전을 첫 번째로 추측하지 않고 이름 대신 UUID와 원본 해시를 확인한다.
#[test]
fn port_matching_requires_the_same_pinned_result_and_order()
{
    let first = Uuid::from_u128(110);
    let second = Uuid::from_u128(111);
    let source = json!({"kind":"solver","artifact_id":"completed"});
    let pin = json!({"identity_hash":"identity","dataset_sha256":"network"});
    let conditions = json!(
    {
        "source":source, "pin":pin, "port_ids":[first,second], "lookup_revision":"saved", "sample_count":101,
        "reference_planes":["x=5 mm","x=25 mm"], "z0_ohm":[[50,0],[75,0]], "z0_frequency_dependent":false
    });
    let mut detail = json!({"source":source,"pin":pin,"source_revision":{"id":"saved"},"descriptor":conditions});
    assert_eq!(samples::matching_index(&detail, &conditions, second), Some(1));
    assert_eq!(samples::matching_index(&detail, &conditions, first), Some(0));
    assert!(samples::matching_index(&detail, &conditions, Uuid::from_u128(112)).is_none());
    for key in ["port_ids","source","lookup_revision","z0_ohm","sample_count","reference_planes","pin"]
    {
        let mut wrong = conditions.clone();
        wrong[key] = Value::Null;
        assert!(samples::matching_index(&detail, &wrong, second).is_none());
    }
    let mut duplicate = conditions.clone();
    duplicate["port_ids"] = json!([second,second]);
    detail["descriptor"] = duplicate.clone();
    assert!(samples::matching_index(&detail, &duplicate, second).is_none());
}

/// @brief 같은 기준면, 다른 원문과 양쪽 미정을 서로 다른 상태로 표시한다.
#[test]
fn absent_references_are_not_equality()
{
    assert_eq!(table::plane_state(&json!("x=5"), &json!("x=5")), "기준면 원문 동일");
    assert_eq!(table::plane_state(&json!("x=5"), &json!("x=5.0")), "기준면 원문 다름");
    assert_eq!(table::plane_state(&json!(" "), &Value::Null), "기준면 비교 미정");
    assert_eq!(samples::impedance(&json!([75,0])), "75 Ω");
    assert_eq!(samples::impedance(&json!([75,-2])), "75 -2j Ω");
    assert_eq!(samples::impedance(&json!([75,null])), "미정");
    assert_eq!(samples::impedance(&Value::Null), "미정");
}

/// @brief 양끝의 한 표본과 101점의 마지막 주파수에서 배열 밖으로 이동하지 않는다.
#[test]
fn frequency_navigation_stays_on_the_original_grid()
{
    assert_eq!(samples::position(0, 101, "end"), Some(100));
    assert_eq!(samples::position(100, 101, "right"), Some(100));
    assert_eq!(samples::position(100, 101, "left"), Some(99));
    assert_eq!(samples::position(99, 101, "home"), Some(0));
    assert_eq!(samples::position(0, 1, "left"), Some(0));
    assert!(samples::position(0, 0, "right").is_none());
    assert!(samples::position(1, 1, "home").is_none());
    assert!(samples::position(0, 101, "tab").is_none());
}

/// @brief 사용자가 바꾼 좌표와 채택 원문을 구별하고 다른 급전의 채택값과 사유를 재사용하지 않는다.
#[test]
fn adoption_uses_the_same_selection_port_field_and_reason()
{
    let port = Uuid::from_u128(10);
    let selection = Uuid::from_u128(20);
    let original = json!({"start":[{"dimension":"length","value_si":0.012}]});
    let stored = json!({"start":[{"dimension":"length","value_si":0.0121}]});
    let decision = json!(
    {
        "target":{"collection":"ports", "id":port, "field":"excitation_box"},
        "basis":"user_override", "reason":"두께 확인", "value_json":original.to_string()
    });
    let doc = json!(
    {
        "ports":[{"id":port,"excitation_box":stored}],
        "extensions":{"rfad.pcb-selection":{"history":[{"id":selection,"decisions":[decision]}]}}
    });
    let report = json!(
    {
        "id":port, "adoption_evidence":[
            {"selection_id":selection,"field":"excitation_box","basis":"user_override","reason":"두께 확인"}
        ]
    });
    let values = assignment::changes(&doc, &report).unwrap();
    assert_eq!(values.len(), 1);
    assert_eq!(values[0].adopted, original);
    assert_eq!(values[0].saved, stored);
    assert!(adoption::display("excitation_box", &values[0].adopted).contains("X 12 mm"));
    assert!(adoption::display("excitation_box", &values[0].saved).contains("X 12.1 mm"));
    for key in ["reason","selection_id","field","basis"]
    {
        let mut wrong = report.clone();
        wrong["adoption_evidence"][0][key] = Value::Null;
        assert!(assignment::changes(&doc, &wrong).is_err());
    }
    let mut changed = report;
    changed["id"] = json!(Uuid::from_u128(11));
    assert!(assignment::changes(&doc, &changed).is_err());
}

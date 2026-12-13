//! @brief 문제표와 실제 기판 이동에 공통인 진단 판정과 개정 경계를 확인한다.

use super::*;
use navigation::Action;
use serde_json::json;

/// @brief 문제표와 규칙 검사표의 용어를 맞추되 상세와 미등록 규칙에는 원문을 보존한다.
#[test]
fn localized_subject_preserves_diagnostic_key()
{
    let row = json!({"details":{"rule":"board_width_max"}});
    assert_eq!(problem_subject(&row, &Value::Null), "기판 X 최대 크기");
    assert!(diagnostic_title(&row).contains("board_width_max"));
    let path = json!({"field_paths":["manufacturing.rules.minimum_annular_ring"]});
    assert_eq!(problem_subject(&path, &Value::Null), "최소 환형 링");
    let unknown = json!({"details":{"rule":"custom_rule"}});
    assert_eq!(problem_subject(&unknown, &Value::Null), "custom_rule");
}

/// @brief 직접 입력값과 매개변수 참조를 구분한다.
#[test]
fn only_direct_quantity_problems_open_geometry_inputs()
{
    let id = Uuid::from_u128(3);
    let document = json!({"geometry":[{"id":id,"width":{"value_si":null},
        "start":[{"parameter_id":Uuid::from_u128(4)},{"value_si":null}]}]});
    let path = |field: &str| json!({"field_paths":[format!("geometry.{id}.{field}")]});
    let input = geometry_input(&path("width"), &document).expect("직접 선폭 입력");
    assert_eq!(input.geometry, id);
    assert_eq!(input.field, "width.value");
    assert!(geometry_input(&path("start[0]"), &document).is_none());
    assert_eq!(geometry_input(&path("start[1]"), &document).unwrap().field, "start.1.value");
}

/// @brief 금지 영역 자체를 도체로 오인하지 않고 검사 시점의 이름을 보존한다.
#[test]
fn keepout_retains_its_original_conductor_and_coordinate()
{
    let keepout = Uuid::from_u128(10);
    let line = Uuid::from_u128(11);
    let row = json!({"entity_ids":[keepout, line], "details":{"rule":"pcb_keepout","location_mm":[3.0,6.0]}});
    let original = json!({"conductor_labels":{(line.to_string()):"선 02"}});
    let current = json!({"conductor_labels":{(line.to_string()):"급전선"}});
    assert_eq!(conductors(&row, &original).collect::<Vec<_>>(), vec![(line, "선 02")]);
    assert_eq!(problem_subject(&row, &current), "급전선");
    assert_eq!(problem_subject(&row, &original), "선 02");
    assert_eq!(location(&row), Some([3.0, 6.0]));
    assert_eq!(Action::resolve(true, false, conductors(&row, &original).map(|(id, _)| id)), Action::Locate(line));
}

/// @brief 이전 개정은 재검사만 허용하고 입력란과 다중 도체의 선택을 별도로 처리한다.
#[test]
fn recheck_takes_priority_over_input_and_location()
{
    let targets = [Uuid::from_u128(3), Uuid::from_u128(4)];
    assert_eq!(Action::resolve(false, true, targets.into_iter()), Action::Recheck);
    assert_eq!(Action::resolve(false, false, targets.into_iter().take(1)), Action::Recheck);
    assert_eq!(Action::resolve(true, true, targets.into_iter()), Action::Input);
    assert_eq!(Action::resolve(true, false, targets.into_iter()), Action::Choose);
    assert_eq!(Action::resolve(true, false, std::iter::empty()), Action::Detail);
}

/// @brief 미평가와 차단을 구분하고 잘못된 좌표를 임의의 점으로 대체하지 않는다.
#[test]
fn incomplete_diagnostics_do_not_invent_a_location_or_limit()
{
    for raw in [json!(null), json!([3.0]), json!([3.0, "6"]), json!([1.0, 2.0, 3.0])]
    {
        let row = json!({"severity":"warning","details":{"status":"not_evaluated","location_mm":raw}});
        assert_eq!(severity(&row), "미평가");
        assert!(location(&row).is_none());
        assert!(limit_values(&row).is_none());
    }
    let row = json!({"severity":"blocking","details":{"measured":0.7,"limit":0.8,"unit":"mm"}});
    assert_eq!(severity(&row), "차단");
    assert_eq!(limit_values(&row).as_deref(), Some("측정 0.7 mm · 한계 0.8 mm"));
}

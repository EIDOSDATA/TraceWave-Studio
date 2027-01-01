//! @brief 포트와 끝점에 따라 차단 안내와 초점이 함께 바뀌는지 확인한다.

use super::diagnostics::Conflicts;
use serde_json::{Value, json};
use uuid::Uuid;

/// @brief 창을 나가려다 계속 편집할 때 빈 근거와 비유한 좌표는 유지하고 교정한 값은 건너뛴다.
#[test]
fn pending_input_errors_take_precedence_only_until_corrected()
{
    let end_y = super::Rejected::Coordinate(1, 1);
    for raw in ["NaN", "inf", "-inf", "  ", "문자", "1e999"]
    {
        assert!(end_y.unresolved(raw));
    }
    assert!(!end_y.unresolved(" 4.500 "));
    assert!(super::Rejected::Reason.unresolved("  "));
    assert!(!super::Rejected::Reason.unresolved("급전 근거"));
}

/// @brief 한쪽 끝점의 차단 진단을 만든다.
fn issue(id: Uuid, endpoint: &str) -> Value
{
    json!({"code":"port_not_on_selected_layer","severity":"blocker","object_id":id,"endpoint":endpoint})
}

/// @brief 중복 진단과 다른 급전의 차단이 섞여도 입력 우선순위와 접면 단위를 유지한다.
#[test]
fn conflicts_are_scoped_and_sorted_by_endpoint()
{
    let port = Uuid::from_u128(7);
    let other = Uuid::from_u128(8);
    let issues = json!([issue(other, "stop"), issue(port, "stop"), issue(port, "start"), issue(port, "stop")]);
    let both = Conflicts::new(port, &issues, [Some(0.035), Some(0.6008000000000001)]);
    assert_eq!(both.first(), (0, 2));
    assert_eq!(both.summary().as_deref(), Some("시작 Z 접면 0.035 mm · 끝 Z 접면 0.6008 mm"));
    let stop = Conflicts::new(other, &issues, [Some(0.035), None]);
    assert_eq!(stop.first(), (1, 2));
    assert_eq!(stop.summary().as_deref(), Some("끝 Z 접면 확인 필요"));
}

/// @brief 끝점이 없거나 불확실한 진단에서 좌표를 임의로 지목하지 않는다.
#[test]
fn warnings_and_other_blockers_do_not_redirect_focus()
{
    let port = Uuid::from_u128(7);
    let mut warning = issue(port, "start");
    warning["severity"] = json!("warning");
    let mut other = issue(port, "stop");
    other["code"] = json!("port_coordinates_require_review");
    let mut missing = issue(port, "stop");
    missing["object_id"] = Value::Null;
    let issues = json!([warning, other, issue(port, "unknown"), missing, issue(Uuid::nil(), "stop")]);
    let none = Conflicts::new(port, &issues, [Some(1.), Some(2.)]);
    assert_eq!(none.first(), (0, 0));
    assert!(none.summary().is_none());
}

/// @brief 한 끝점을 고친 뒤에는 직전 차단이나 이전 기준값이 남지 않는다.
#[test]
fn only_remaining_surface_is_explained()
{
    let port = Uuid::nil();
    let start = Conflicts::new(port, &json!([issue(port, "start")]), [Some(-0.0025), None]);
    assert_eq!(start.summary().as_deref(), Some("시작 Z 접면 -0.0025 mm"));
    assert_eq!(start.first(), (0, 2));
    let clear = Conflicts::new(port, &Value::Null, [None; 2]);
    assert!(clear.summary().is_none());
    assert_eq!(clear.first(), (0, 0));
}

//! @brief 검토한 좌표와 편집 중인 원문을 구별하고 종이 범위를 확인한다.

use super::{coordinates, pending, point};
use serde_json::json;

/// @brief 선택 전에는 게시가 가능하지만 선택 후 조합 중이거나 원문이 달라지면 보류한다.
#[test]
fn edited_text_waits_for_an_explicit_decision()
{
    let original = Some("132.25, 266.75");
    assert!(!pending(None, None));
    assert!(!pending(None, original));
    assert!(!pending(original, original));
    assert!(pending(original, None));
    assert!(pending(original, Some("133.25, 266.75")));
    assert!(pending(original, Some("132.250, 266.75")));
    assert!(pending(original, Some("")));
}

/// @brief 경계 위 좌표와 한 단계 밖의 값을 반올림 없이 구별한다.
#[test]
fn pin_bounds_include_edges_but_not_unavailable_values()
{
    let limits = json!([10, 20, 250, 300]);
    assert_eq!(point(Some("10, 300"), &limits).unwrap(), [10., 300.]);
    assert_eq!(point(Some("133.25, 266.75"), &limits).unwrap(), [133.25, 266.75]);
    assert!(point(None, &limits).is_err());
    for value in ["NaN, 40", "10, inf", "10,20,30", "9.9999, 40", "10, 300.001", "", "1"]
    {
        assert!(point(Some(value), &limits).is_err());
    }
    assert!(point(Some("10, 30"), &json!([0, null, 20, 40, 50])).is_err());
}

/// @brief 실수 원문을 다시 읽고 위치를 확인할 수 없는 치수는 거부한다.
#[test]
fn missing_points_do_not_replace_the_last_review()
{
    assert_eq!(coordinates(&json!({"point_mm":[132.25,266.75]})).unwrap(), "132.25, 266.75");
    assert!(coordinates(&json!({"point_mm":[null, 5]})).is_err());
    assert!(coordinates(&json!({})).is_err());
}

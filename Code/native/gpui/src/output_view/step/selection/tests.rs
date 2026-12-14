//! @brief 표와 메시의 순서 및 화면 이름에 의존하지 않는 선택을 확인한다.

use super::{destination, find_body, identities, precise};
use serde_json::json;
use uuid::Uuid;

/// @brief 같은 이름의 두 몸체를 서로 다른 순서로 받아도 원본 식별자로 연결한다.
#[test]
fn equal_names_and_reordered_bodies_remain_distinct()
{
    let a = Uuid::from_u128(1);
    let b = Uuid::from_u128(2);
    let bodies = [json!({"id":b, "label":"도체", "volume_mm3":10}),
        json!({"id":a, "label":"도체", "volume_mm3":20})];
    assert_eq!(identities(&bodies), Some(vec![b, a]));
    assert_eq!(find_body(&bodies, a).unwrap()["volume_mm3"], 20);
    assert_eq!(find_body(&bodies, b).unwrap()["volume_mm3"], 10);
    assert!(find_body(&bodies, Uuid::from_u128(3)).is_none());
}

/// @brief 일부 식별자가 없거나 중복되면 임의의 몸체를 지목하지 않는다.
#[test]
fn ambiguous_body_identities_are_not_selectable()
{
    let id = Uuid::from_u128(9);
    for row in [json!({}), json!({"id":null}), json!({"id":"invalid"}), json!({"id":id})]
    {
        assert!(identities(&[json!({"id":id}), row]).is_none());
    }
}

/// @brief 빈 표와 한 행에서 경계 밖으로 이동하지 않는다.
#[test]
fn row_navigation_preserves_endpoints()
{
    assert_eq!(destination("end", 0, 0), None);
    assert_eq!(destination("down", 0, 1), Some(0));
    assert_eq!(destination("up", 0, 5), Some(0));
    assert_eq!(destination("down", 1, 5), Some(2));
    assert_eq!(destination("end", 2, 5), Some(4));
    assert_eq!(destination("home", 4, 5), Some(0));
    assert_eq!(destination("enter", 2, 5), None);
}

/// @brief 좁은 패널에서도 작은 오차가 0이 되거나 유효 자릿수를 잃지 않는다.
#[test]
fn displayed_errors_round_trip_without_rounding()
{
    for value in [6.938893903907228e-18, 3.885780586188048e-16, -1e-23]
    {
        let data = json!(value);
        let text = precise(&data);
        assert!(text.contains('e'));
        assert_eq!(text.parse::<f64>().unwrap(), data.as_f64().unwrap());
    }
    assert_eq!(precise(&json!(0.000001)), "0.000001");
    assert_eq!(precise(&json!(0)), "0");
    assert_eq!(precise(&json!(null)), "미기록");
}

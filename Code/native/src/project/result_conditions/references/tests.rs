//! @brief 다중 포트의 기준 조건에 미정값이 섞여도 기록된 값과 미정 범위를 구별한다.

use super::super::{ComparisonSource, condition_differences};
use serde_json::{Value, json};

mod recorded;

/// @brief 두 자료에서 지정한 조건 행만 읽고 원래 자료를 변경하지 않는다.
fn comparison(left: &Value, right: &Value, field: &str) -> Value
{
    let empty = Value::Null;
    let sources = [left, right].map(|dataset| ComparisonSource
    {
        document: &empty,
        dataset,
        revision: &empty,
    });
    condition_differences(sources).into_iter().find(|row| row["field"] == field).unwrap()
}

/// @brief 기준 임피던스가 전부 비어 있는 표는 임피던스 자체가 없는 자료와 같이 취급한다.
#[test]
fn all_unknown_impedances_are_missing()
{
    let empty = json!({"z0_ohm": [[null, null], [null, null]]});
    let known = json!({"z0_ohm": [[[50, 0], [75, 0]], [[50, 0], [75, 0]]]});
    for other in [&empty, &Value::Null]
    {
        let row = comparison(&empty, other, "z0_ohm");
        assert_eq!(row["left_state"], "missing");
        assert_eq!(row["right_state"], "missing");
        assert_eq!(row["difference"], "both_unknown");
        assert_eq!(row["left_display"], "미정");
    }
    let row = comparison(&known, &empty, "z0_ohm");
    assert_eq!(row["difference"], "one_unknown");
    assert_eq!(row["left_state"], "recorded");
    assert_eq!(row["right_state"], "missing");
    assert_eq!(row["left_display"], "50 ohm; 75 ohm");
    assert_eq!(comparison(&known, &known, "z0_ohm")["difference"], "equal");
}

/// @brief 같은 위치의 미정 기준을 일치로 승격하지 않고 다른 위치에서 확인된 차이는 유지한다.
#[test]
fn partial_reference_rows_keep_known_values_and_differences()
{
    let partial = json!({
        "reference_planes": ["급전 접면", null],
        "z0_ohm": [[[50, 0], [75, 0]], [[50, 0], null]]
    });
    let mut changed = partial.clone();
    changed["reference_planes"][0] = json!("기판 외곽");
    changed["z0_ohm"][1][0] = json!([50, 1]);
    for (field, shown) in [
        ("reference_planes", "급전 접면; 미정"),
        ("z0_ohm", "50 ohm; 75 ohm (주파수별 값)"),
    ]
    {
        let row = comparison(&partial, &partial, field);
        assert_eq!(row["difference"], "both_unknown");
        assert_eq!(row["left_state"], "recorded");
        assert_eq!(row["left_display"], shown);
        assert_eq!(row["affects_math"], true);
        assert_eq!(comparison(&partial, &changed, field)["difference"], "different");
    }
    let unknown = json!({"reference_planes": ["급전 접면", "unknown"]});
    assert_eq!(comparison(&unknown, &unknown, "reference_planes")["difference"], "both_unknown");
}

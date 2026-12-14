//! @brief 설치 비교의 정확한 필드 주파수와 성분별 기준점을 검증한다.

use super::*;

mod recorded;

/// @brief 단일 주파수의 모니터만 채택하고 1 Hz 차이나 비어 있는 기록은 허용하지 않는다.
#[test]
fn field_monitor_requires_exact_frequency()
{
    let fields = json!({"monitors":[
        {"frequency_hz":[2.5e9]},
        {"frequency_hz":[2500000001.]},
        {"frequency_hz":[]},
        {"frequency_hz":[2.5e9,2.8e9]}
    ]});
    assert_eq!(monitors(&fields, 2.5e9).collect::<Vec<_>>(), vec![&fields["monitors"][0]]);
    assert_eq!(monitors(&fields, 2.8e9).count(), 0);
    assert_eq!(monitors(&Value::Null, 2.5e9).count(), 0);
}

/// @brief 좌표의 평균 대신 각 축에서 기록한 실제 표본의 번호를 선택한다.
#[test]
fn field_center_selects_a_recorded_index_on_each_axis()
{
    let mut component = json!({"coordinates_mm":{"x":[0,1,2,9],"y":[1,5,14],"z":[0.5]}});
    assert_eq!(center(&component).unwrap(), [2, 1, 0]);
    component["coordinates_mm"]["y"] = json!([]);
    assert!(center(&component).is_err());
}

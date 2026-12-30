//! @brief 후보의 설치 조건을 읽을 때 수치, 단위와 원문을 보존하고 미정과 표시 오류를 구분한다.

use super::condition_value;
use serde_json::json;

/// @brief 저장 단위를 화면에서만 바꾸고 영과 소수, 음수도 그대로 표시한다.
#[test]
fn quantities_keep_the_number_and_show_one_unit()
{
    for (key, unit, number, expected) in [
        ("temperature", "degC", json!(23.5), "23.5 °C"),
        ("temperature", "degC", json!(-273.15), "-273.15 °C"),
        ("humidity", "%", json!(0), "0 %"),
        ("humidity", "%", json!(42.125), "42.125 %"),
        ("humidity", "%", json!(100), "100 %"),
    ]
    {
        let field = json!({"key": key, "unit": unit, "value": {"number": number, "unit": unit}});
        let original = field.clone();
        assert_eq!(condition_value(&field), expected);
        assert_eq!(field, original);
    }
}

/// @brief 한글 실장 조건과 사용자 기호를 유지하고 미정 습도에 수치나 단위를 채우지 않는다.
#[test]
fn original_text_and_explicit_missing_values_stay_distinct()
{
    let original = "급전 커넥터 수평 실장 · A/B";
    let field = json!({"key": "fabrication_mounting", "unit": null, "value": original});
    assert_eq!(condition_value(&field), original);
    let mut calibration = json!({"key": "measurement_calibration", "unit": null, "value": null});
    assert_eq!(condition_value(&calibration), "미정");
    calibration["value"] = json!("미정");
    assert_eq!(condition_value(&calibration), "“미정” (직접 입력)");
    assert_eq!(condition_value(&json!({"key": "humidity", "unit": "%", "value": null})), "미정");
}

/// @brief 손상된 수량을 정상 수치나 미정으로 표시하지 않는다.
#[test]
fn broken_quantities_need_review()
{
    for field in [
        json!({"key": "temperature", "unit": "degC"}),
        json!({"key": "temperature", "unit": "degC", "value": "23.5"}),
        json!({"key": "temperature", "unit": "degC", "value": {"number": 293, "unit": "K"}}),
        json!({"key": "humidity", "unit": "%", "value": {"number": "0", "unit": "%"}}),
        json!({"key": "humidity", "unit": "degC", "value": {"number": 12, "unit": "degC"}}),
        json!({"key": "humidity", "unit": "%", "value": {"number": 10}}),
    ]
    {
        assert_eq!(condition_value(&field), "값 확인 필요");
    }
}

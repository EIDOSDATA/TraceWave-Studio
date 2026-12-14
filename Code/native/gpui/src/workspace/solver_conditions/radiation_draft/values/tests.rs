//! @brief 방사 기록의 선택 입력, 경계값과 잘못된 항목의 복귀 경로를 검증한다.

use super::{Error, FIELDS, json, settings};

const BAND: [f64; 2] = [2e9, 4e9];
const VALUES: [&str; FIELDS.len()] = ["조건", "2000000000", "2498000000", "4000000000", "10", "15", "5.25"];

/// @brief 잘못된 원문 한 곳만 바꿔 해당 입력의 진단 경로와 안내를 돌려받는다.
fn rejected(index: usize, raw: &str) -> String
{
    let mut values = VALUES;
    values[index] = raw;
    let error = settings(true, BAND, values).unwrap_err();
    let Error::FieldContext { cause, path } = error else
    {
        panic!("입력 위치가 없는 방사 설정 오류");
    };
    assert_eq!(path, FIELDS[index].2);
    cause.to_string()
}

/// @brief 양쪽 대역 경계를 포함하고 정수 주파수와 소수 거리의 숫자 형식을 유지한다.
#[test]
fn preserves_numeric_types_and_band_endpoints()
{
    let actual = settings(true, BAND, VALUES).unwrap().unwrap();
    assert_eq!(actual, json!({
        "frequency_hz": [2000000000_u64, 2498000000_u64, 4000000000_u64],
        "theta_step_deg": 10,
        "phi_step_deg": 15,
        "box_clearance_mm": 5.25,
    }));
}

/// @brief 마지막 선택 주파수와 자동 거리는 저장하지 않으며 꺼진 기록의 입력은 무시한다.
#[test]
fn omits_disabled_and_automatic_values()
{
    assert_eq!(settings(false, BAND, ["오류"; FIELDS.len()]).unwrap(), None);
    let mut values = VALUES;
    values[6] = "  ";
    values[3] = "";
    let pair = settings(true, BAND, values).unwrap().unwrap();
    assert_eq!(pair["frequency_hz"], json!([2000000000_u64, 2498000000_u64]));
    assert!(pair.get("box_clearance_mm").is_none());
    values[2] = " ";
    let single = settings(true, BAND, values).unwrap().unwrap();
    assert_eq!(single["frequency_hz"], json!([2000000000_u64]));
}

/// @brief 필수 입력과 중간 누락, 각 칸의 대역과 앞선 값과의 순서 위반을 구별한다.
#[test]
fn identifies_each_invalid_frequency()
{
    assert_eq!(FIELDS[1].2, "settings.radiation.frequency_hz");
    assert_eq!(FIELDS[2].2, "settings.radiation.frequency_hz[1]");
    assert_eq!(FIELDS[3].2, "settings.radiation.frequency_hz[2]");
    assert!(rejected(1, "").contains("한 개 이상"));
    assert!(rejected(2, " ").contains("주파수 2"));
    for index in 1..=3
    {
        assert!(rejected(index, "1999999999").contains("해석 대역"));
        assert!(rejected(index, "4000000001").contains("해석 대역"));
        assert!(rejected(index, "NaN").contains("유한"));
    }
    assert!(rejected(2, "2000000000").contains("앞 주파수"));
    assert!(rejected(3, "2100000000").contains("앞 주파수"));
}

/// @brief 두 각도에서 지원 간격을 동일하게 적용하고 유효하지 않은 원문은 해당 칸에 남긴다.
#[test]
fn checks_both_angle_steps()
{
    for index in [4, 5]
    {
        for raw in ["5", "10", "15", "30"]
        {
            let mut values = VALUES;
            values[index] = raw;
            assert!(settings(true, BAND, values).is_ok());
        }
        assert!(rejected(index, "7").contains("30°"));
        assert!(rejected(index, "10.5").contains("정수"));
    }
}

/// @brief 0을 자동 배치로 바꾸지 않고 거리의 상한만 포함한다.
#[test]
fn distinguishes_zero_from_automatic_clearance()
{
    for raw in ["0", "-0.25", "150.001"]
    {
        assert!(rejected(6, raw).contains("150 mm"));
    }
    assert!(rejected(6, "inf").contains("유한"));
    let mut values = VALUES;
    values[6] = " 150 ";
    let actual = settings(true, BAND, values).unwrap().unwrap();
    assert_eq!(actual["box_clearance_mm"], json!(150));
}

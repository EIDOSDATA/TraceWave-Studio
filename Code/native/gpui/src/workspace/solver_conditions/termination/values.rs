//! @brief 종료 조건을 정수 단계와 무차원 에너지 비율로 구분하고 범위를 안내한다.

use super::{Error, FIELDS, Result};

/// @brief 코어가 확인할 두 수량을 해석하되 편집 원문은 바꾸지 않는다.
pub(super) fn limits(steps: &str, energy: &str) -> Result<(u64, f64)>
{
    let steps = steps.trim().parse::<u64>().ok().filter(|value| (1000..=200_000).contains(value))
        .ok_or_else(|| Error::FieldContext
        {
            cause: Box::new(Error::Unit("1000~200000 사이의 정수를 입력하십시오.")),
            path: FIELDS[1].3,
        })?;
    let energy = energy.trim().parse::<f64>().ok().filter(|value| (1e-9..=1e-3).contains(value))
        .ok_or_else(|| Error::FieldContext
        {
            cause: Box::new(Error::Unit("1e-9~1e-3 사이의 유한한 비율을 입력하십시오.")),
            path: FIELDS[2].3,
        })?;
    Ok((steps, energy))
}

/// @brief 정수 단계와 에너지 비율의 양 끝을 포함하고 지수 표기를 허용한다.
#[test]
fn termination_includes_both_limits()
{
    assert_eq!(limits("1000", "1e-9").unwrap(), (1000, 1e-9));
    assert_eq!(limits("200000", "0.001").unwrap(), (200_000, 1e-3));
    assert_eq!(limits(" 24000 ", " 2.5E-5 ").unwrap(), (24_000, 0.000025));
}

/// @brief 비어 있거나 범위를 벗어난 수량의 진단을 서로 다른 입력에 연결한다.
#[test]
fn termination_targets_the_first_invalid_value()
{
    for steps in ["", "999", "200001", "2.5", "-1"]
    {
        assert!(matches!(limits(steps, "NaN"), Err(Error::FieldContext { path: "settings.max_timesteps", .. })));
    }
    for energy in ["", "0", "1e-10", "0.002", "NaN", "inf", "-0.001"]
    {
        assert!(matches!(limits("24000", energy), Err(Error::FieldContext { path: "settings.end_criterion", .. })));
    }
}

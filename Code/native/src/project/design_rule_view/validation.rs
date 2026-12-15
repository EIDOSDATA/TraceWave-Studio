//! @brief 기판 한계, 매개변수와 제조 규칙의 초안을 개정 생성 없이 실제 저장 경로의 기준으로 검사한다.

use crate::project::design_edit::rules::{RULES, check_manufacturing_range, check_rule_text};
use super::{BOARD_LIMITS, Error, Project, Result, Value, finite, json, unit_scale};
use crate::project::design_edit::target::{check_board_size, check_parameter_order};

/// @brief 입력 표기와 단위 배율을 반영한 뒤 저장할 SI 값의 유한성을 확인한다.
pub(super) fn scaled_value(value: &Value, scale: f64, path: &str) -> Result<f64>
{
    let number = finite(value, path)? * scale;
    if !number.is_finite()
    {
        return Err(Error::at_path("E_UNIT", "유한한 숫자를 입력하십시오.", path));
    }
    Ok(number + 0.0)
}

impl Project
{
    /// @brief 직접 입력한 기판 치수만 검사한다. 미정과 적용 제외는 편집 모드로 구분한다.
    pub fn check_desktop_board_limit(key: &str, entered: &str, unit: &str) -> Result<()>
    {
        if !BOARD_LIMITS.iter().any(|limit| limit.0 == key)
        {
            return Err(Error::at_path("E_SCHEMA", "기판 한계 항목을 확인하십시오.", key));
        }
        let scale = unit_scale(unit, "length")
            .ok_or_else(|| Error::at_path("E_UNIT", "수량 차원과 단위가 다릅니다.", &format!("{key}.unit")))?;
        let path = format!("{key}.value");
        let number = scaled_value(&json!(entered), scale, &path)?;
        check_board_size(Some(number), &path)
    }

    /// @brief 매개변수의 차원과 현재 칸의 표시 단위로 새 경계를 환산한다. 음수와 영도 허용한다.
    pub fn desktop_parameter_bound_si(entered: &str, unit: &str, dimension: &str) -> Result<f64>
    {
        let scale = unit_scale(unit, dimension)
            .ok_or_else(|| Error::at_path("E_UNIT", "수량 차원과 단위가 다릅니다.", "unit"))?;
        scaled_value(&json!(entered), scale, "value")
    }

    /// @brief 사용자가 고친 값과 저장된 원래 값을 실제 적용과 같은 SI 기준으로 대조한다.
    pub fn check_desktop_parameter_order(minimum: f64, maximum: f64) -> Result<()>
    {
        if !minimum.is_finite() || !maximum.is_finite()
        {
            return Err(Error::Unit("유한한 숫자를 입력하십시오."));
        }
        check_parameter_order(Some(minimum), Some(maximum), "parameter_bounds")
    }

    /// @brief 원래 표기와 단위로 입력한 제조 한계를 SI로 환산하고 해당 칸에 맞는 교정 방법을 알린다.
    pub fn check_desktop_manufacturing_limit(key: &str, entered: &str, unit: &str) -> Result<()>
    {
        let (_, _, dimension, positive) = RULES.into_iter().find(|rule| rule.0 == key)
            .ok_or_else(|| Error::at_path("E_SCHEMA", "제조 규칙 항목을 확인하십시오.", key))?;
        let scale = unit_scale(unit, dimension)
            .ok_or_else(|| Error::at_path("E_UNIT", "수량 차원과 단위가 다릅니다.", &format!("{key}.unit")))?;
        let path = format!("{key}.value");
        let number = scaled_value(&json!(entered), scale, &path)?;
        check_manufacturing_range(number, dimension, positive, &path).map_err(|error|
        {
            match error
            {
                Error::Diagnostic { code: "E_UNIT", .. } =>
                {
                    let message = if positive
                    {
                        "0보다 큰 값을 입력하십시오."
                    }
                    else
                    {
                        "0 이상의 값을 입력하십시오."
                    };
                    Error::at_path("E_UNIT", message, &path)
                }
                other => other,
            }
        })
    }

    /// @brief 개정 또는 규칙 이름의 공백을 임의로 잘라내지 않고 저장 시의 글자 수를 확인한다.
    pub fn check_desktop_rule_text(key: &str, entered: &str) -> Result<()>
    {
        check_rule_text(&json!(entered), key, key)
    }

    /// @brief 입력 화면과 요청 검증에 같은 공백·문자 수·널 문자 기준을 적용한다.
    pub fn check_desktop_rule_reason(reason: &str) -> Result<()>
    {
        if reason.trim().is_empty() || reason.chars().count() > 512 || reason.contains('\0')
        {
            return Err(Error::Schema("설계 문자열이 유효하지 않습니다.").at_field("reason"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 숫자 구분자와 지수 표기는 허용하되 영과 잘못된 단위, 환산 후 영이 되는 길이는 거절한다.
    #[test]
    fn board_limits_use_the_persisted_length_scale()
    {
        for (key, _) in BOARD_LIMITS
        {
            for (value, unit) in [(" 1_0 ", "mm"), ("1.1", "m"), ("7e-3", "um")]
            {
                Project::check_desktop_board_limit(key, value, unit).unwrap();
            }
            for value in ["", "-", "-1", "0", "1__0", "1e-322", "NaN", "1e999", "10 mm"]
            {
                assert!(Project::check_desktop_board_limit(key, value, "mm").is_err());
            }
            assert!(Project::check_desktop_board_limit(key, "1", "deg").is_err());
        }
        assert!(Project::check_desktop_board_limit("minimum", "10", "mm").is_err());
        assert!(scaled_value(&json!("1e308"), 1e9, "value").is_err());
    }

    /// @brief 변경 사유의 길이는 한글 문자 수로 계산하고 기존 요청의 진단 경로를 보존한다.
    #[test]
    fn rule_reason_keeps_its_limit_and_input_path()
    {
        Project::check_desktop_rule_reason(&"층".repeat(512)).unwrap();
        for value in [" ", "층\0위치", &"층".repeat(513)]
        {
            assert!(matches!(Project::check_desktop_rule_reason(value),
                Err(Error::FieldContext { path: "reason", .. })));
        }
    }
}

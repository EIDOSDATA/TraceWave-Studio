//! @brief 잘못 입력한 격자 수준을 원래 행에 연결하고 숫자 원문을 보존한다.

use super::{Error, Result, Value, output_number};

pub(super) const PATHS: [&str; 6] = [
    "grid_levels_mm[0]", "grid_levels_mm[1]", "grid_levels_mm[2]",
    "grid_levels_mm[3]", "grid_levels_mm[4]", "grid_levels_mm[5]",
];

/// @brief 입력 순서대로 네이티브 연구의 허용 범위와 감소 순서를 확인한다.
pub(super) fn level(input: &str, index: usize, previous: Option<&Value>) -> Result<Value>
{
    let path = *PATHS.get(index).ok_or(Error::Schema("격자 수준은 여섯 개까지 입력할 수 있습니다."))?;
    let number = output_number(input, path)?;
    let valid = number.as_f64().is_some_and(|value|
    {
        (0.05..=5.).contains(&value) && previous.and_then(Value::as_f64).is_none_or(|coarse| coarse > value)
    });
    if !valid
    {
        return Err(Error::FieldContext
        {
            cause: Box::new(Error::Schema("격자 수준은 0.05~5 mm 범위에서 앞 단계보다 작게 입력하십시오.")),
            path,
        });
    }
    Ok(number)
}

#[cfg(test)]
mod tests
{
    use super::{Error, PATHS, level};
    use serde_json::json;

    /// @brief 값이 없거나 유한하지 않아도 첫 행으로 이동하지 않는다.
    #[test]
    fn invalid_level_reports_its_own_row()
    {
        for (index, input) in ["", "두 번째", "0.049", "5.01", "NaN", "Inf"].iter().enumerate()
        {
            assert!(matches!(level(input, index, None), Err(Error::FieldContext { path, .. }) if path == PATHS[index]));
        }
    }

    /// @brief 경곗값을 허용하고 중복·역순 수준은 뒤쪽 행에서 거절한다.
    #[test]
    fn coarse_before_fine_including_bounds()
    {
        let coarse = level("5", 0, None).unwrap();
        assert_eq!(level("0.05", 1, Some(&coarse)).unwrap(), json!(0.05));
        for value in ["1.2", "1.21"]
        {
            assert!(matches!(level(value, 1, Some(&json!(1.2))), Err(Error::FieldContext { path, .. }) if path == PATHS[1]));
        }
    }
}

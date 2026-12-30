//! @brief 주파수를 직접 입력 중이어도 비교 기준은 현재 선택한 단위로 환산한다.

use super::{Error, Result, UNITS};

/// @brief 단위 변경만 요청하면 환산값을 입력에도 반영한다. 직접 편집한 원문은 그대로 둔다.
pub(super) fn change_display(
    initial: &str, original_unit: &str, previous: &str, entered: &str, (unit, scale): (&str, f64),
) -> Result<(String, bool)>
{
    let displayed = if initial.is_empty() || unit == original_unit
    {
        initial.to_owned()
    }
    else
    {
        let original_scale = UNITS.iter().find_map(|(name, scale)| (*name == original_unit).then_some(*scale))
            .ok_or(Error::Unit("저장 주파수의 표시 단위를 읽을 수 없습니다."))?;
        let number = initial.parse::<f64>().map_err(|_| Error::Unit("저장 주파수의 수치를 읽을 수 없습니다."))?;
        // @brief 작은 배율의 근삿값을 곱하는 대신 두 단위 간의 정수 배율을 사용한다.
        let converted = if original_scale < scale
        {
            number / (scale / original_scale)
        }
        else
        {
            number * (original_scale / scale)
        };
        if !converted.is_finite() || (number != 0.0 && converted == 0.0)
        {
            return Err(Error::Unit("선택한 단위로 저장 주파수를 표시할 수 없습니다."));
        }
        converted.to_string()
    };
    Ok((displayed, entered == previous))
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn edited_frequency_uses_the_new_unit_for_comparison() -> Result<()>
    {
        let (baseline, replace) = change_display("1575.5", "MHz", "1575.5", "1576", ("GHz", 1e9))?;
        assert!(!replace);
        assert_eq!(baseline, "1.5755");
        assert_ne!("1575.5", baseline);
        let (_, replace) = change_display("1575.5", "MHz", &baseline, "1575.5", ("kHz", 1e3))?;
        assert!(!replace);
        Ok(())
    }

    #[test]
    fn unit_only_round_trip_keeps_the_initial_text_and_blank_state() -> Result<()>
    {
        let (baseline, replace) = change_display("1575.5000", "MHz", "1575.5000", "1575.5000", ("GHz", 1e9))?;
        assert!(replace);
        assert_eq!(baseline, "1.5755");
        assert_eq!(change_display("1575.5000", "MHz", &baseline, &baseline, ("MHz", 1e6))?,
            ("1575.5000".to_owned(), true));
        assert_eq!(change_display("", "MHz", "", "-", ("GHz", 1e9))?, (String::new(), false));
        assert!(change_display("1e308", "GHz", "1e308", "4", ("Hz", 1.)).is_err());
        Ok(())
    }
}

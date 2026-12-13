//! @brief 코어의 연구 사양과 같은 수치 범위를 입력 단계에서 확인해 오류 경로를 보존한다.

use super::Entry;
use super::super::output_number;
use serde_json::Value;
use tracewave_core::{Error, Result};

impl Entry
{
    /// @brief 최소 수준은 정수로, 나머지 한계는 입력한 정밀도 그대로 계획에 전달한다.
    pub(super) fn parse(&self, input: &str) -> Result<Value>
    {
        let at_field = |cause| Error::FieldContext { cause: Box::new(cause), path: self.path };
        if self.key == "minimum_levels"
        {
            let levels = input.trim().parse::<u64>()
                .map_err(|_| at_field(Error::Unit("최소 수준의 개수는 정수로 입력하십시오.")))?;
            if self.path == "port_profile.minimum_levels"
            {
                if levels < 3
                {
                    return Err(at_field(Error::Schema("포트 판정 최소 수준은 3 이상이어야 합니다.")));
                }
            }
            else if !(3..=6).contains(&levels)
            {
                return Err(at_field(Error::Schema("방사와 독립 손실의 판정 최소 수준은 3~6입니다.")));
            }
            return Ok(Value::from(levels));
        }
        let number = output_number(input, self.path)?;
        let value = number.as_f64().filter(|value| value.is_finite())
            .ok_or_else(|| at_field(Error::Unit("유한한 수를 입력하십시오.")))?;
        if let Some(reason) = self.out_of_range(value)
        {
            return Err(at_field(Error::Schema(reason)));
        }
        Ok(number)
    }

    /// @brief 포트와 방사의 복소 S11 한도는 이름이 같아도 상한이 다르다.
    fn out_of_range(&self, value: f64) -> Option<&'static str>
    {
        match self.path
        {
            "loss_profile.max_relative_delta" => (!(1e-4..=0.1).contains(&value))
                .then_some("인접 손실의 상대 변화 한도는 0.0001~0.1입니다."),
            "loss_profile.absolute_fraction_floor" => (!(1e-8..=1e-3).contains(&value))
                .then_some("수용 전력 비율 바닥은 0.00000001~0.001입니다."),
            _ if value <= 0. => Some("비교 한도는 0보다 커야 합니다."),
            _ if self.path.starts_with("radiation_profile.") && self.key.ends_with("_db") =>
                (value > 3.).then_some("지향성과 이득의 차이 한도는 3 dB 이하여야 합니다."),
            _ if self.path.starts_with("radiation_profile.") =>
                (value > 0.25).then_some("방사 비교 한도는 0.25 이하여야 합니다."),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests
{
    use super::{Entry, Error};
    use super::super::{LOSS, PORT, RADIATION};

    /// @brief 접힌 묶음의 오류도 원래 입력 식별자로 복귀할 수 있어야 한다.
    fn rejects(entry: &Entry, input: &str, code: &str)
    {
        let error = entry.parse(input).unwrap_err();
        assert!(error.to_string().starts_with(code), "{} {input}", entry.path);
        assert!(matches!(error, Error::FieldContext { path, .. } if path == entry.path));
    }

    /// @brief 후보 수 상한을 포트 판정의 최소 수준 상한으로 바꾸지 않는다.
    #[test]
    fn minimum_levels_follow_each_profile()
    {
        for entry in [&PORT[0], &RADIATION[0], &LOSS[0]]
        {
            rejects(entry, "2", "E_SCHEMA");
            rejects(entry, "3.0", "E_UNIT");
            assert_eq!(entry.parse(" 3 ").unwrap().as_u64(), Some(3));
            assert_eq!(entry.parse("6").unwrap().as_u64(), Some(6));
        }
        assert_eq!(PORT[0].parse("7").unwrap().as_u64(), Some(7));
        rejects(&RADIATION[0], "7", "E_SCHEMA");
        rejects(&LOSS[0], "7", "E_SCHEMA");
    }

    /// @brief 기준을 나타내는 비율과 작은 분모의 하한은 각각 양 끝을 포함한다.
    #[test]
    fn independent_loss_and_floor_include_both_bounds()
    {
        for (entry, low, high, below, above) in [
            (&LOSS[1], "1e-4", "0.1", "0.00009999", "0.10001"),
            (&LOSS[2], "1e-8", "0.001", "0.0000000099", "0.001001"),
        ]
        {
            for input in [low, high]
            {
                assert_eq!(entry.parse(input).unwrap().as_f64(), Some(input.parse::<f64>().unwrap()));
            }
            rejects(entry, below, "E_SCHEMA");
            rejects(entry, above, "E_SCHEMA");
        }
    }

    /// @brief 포트 한도, 방사 한도와 dB 차이의 서로 다른 임계값을 구별한다.
    #[test]
    fn port_and_radiation_limits_keep_units_and_paths()
    {
        for entry in PORT[1..].iter().chain(&RADIATION[1..])
        {
            rejects(entry, "0", "E_SCHEMA");
            rejects(entry, "-0.001", "E_SCHEMA");
            rejects(entry, "NaN", "E_UNIT");
            rejects(entry, "한글", "E_UNIT");
            assert!(entry.parse("0.000001").is_ok());
        }
        assert!(PORT[1].parse("0.251").is_ok());
        assert!(PORT[2].parse("0.251").is_ok());
        for (index, entry) in RADIATION.iter().enumerate().skip(1)
        {
            if matches!(index, 3 | 4)
            {
                assert!(entry.parse("3").is_ok());
                rejects(entry, "3.001", "E_SCHEMA");
            }
            else
            {
                assert!(entry.parse("0.25").is_ok());
                rejects(entry, "0.251", "E_SCHEMA");
            }
        }
    }
}

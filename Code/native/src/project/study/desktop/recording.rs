//! @brief 연구를 준비하기 전에 방사 기록 초안의 입력 위치와 독립 손실 지원 여부를 확인한다.

#[cfg(test)]
mod tests;

use crate::project::design_sweep::validate_condition;
use crate::{Error, Result};
use serde_json::Value;

const FREQUENCY: &str = "settings.radiation.frequency_hz";

/// @brief 실행 환경과 무관하게 미지원 손실을 차단하고 저장 조건과 같은 주파수·각도·경계 검사를 적용한다.
pub(super) fn validate(settings: &Value) -> Result<()>
{
    if settings.get("power_balance").is_some()
    {
        return Err(Error::Unsupported("현재 네이티브 격자 연구는 유전체와 도체의 독립 손실 적분을 지원하지 않습니다.")
            .at_field("settings.power_balance"));
    }
    if settings.get("radiation").is_none()
    {
        return Ok(());
    }
    match validate_condition(settings)
    {
        Err(Error::FieldContext { cause, path: FREQUENCY }) =>
        {
            Err(Error::FieldContext { cause, path: frequency_field(settings) })
        }
        result => result,
    }
}

/// @brief 공통 검사에서 기록 주파수 오류로 판정한 경우 첫 잘못된 입력의 위치만 구한다.
fn frequency_field(settings: &Value) -> &'static str
{
    let band = &settings["frequency_hz"];
    let (Some(start), Some(stop), Some(values)) = (
        band["start"].as_f64(), band["stop"].as_f64(), settings["radiation"]["frequency_hz"].as_array()
    ) else
    {
        return FREQUENCY;
    };
    let paths = [FREQUENCY, "settings.radiation.frequency_hz[1]", "settings.radiation.frequency_hz[2]"];
    let mut previous = None;
    for (value, path) in values.iter().zip(paths)
    {
        let Some(hz) = value.as_f64() else
        {
            return path;
        };
        if !(start..=stop).contains(&hz) || previous.is_some_and(|last| last >= hz)
        {
            return path;
        }
        previous = Some(hz);
    }
    FREQUENCY
}

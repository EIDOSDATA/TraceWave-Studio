//! @brief 방사 기록 수치를 적용하기 전에 수정할 입력을 개별 경로로 구별한다.

use super::super::termination::output_number;
use super::{FIELDS, RadiationDraft, Workspace};
use gpui::Context;
use serde_json::{Value, json};
use tracewave_core::{Error, Result};

#[cfg(test)]
mod tests;

impl RadiationDraft
{
    /// @brief 초안 원문과 커서는 건드리지 않고 현재 기록 모드의 설정만 만든다.
    pub(super) fn request(&self, cx: &Context<Workspace>) -> Result<Option<Value>>
    {
        let values = self.inputs.each_ref().map(|input| input.read(cx).value());
        settings(self.enabled, self.band, values)
    }
}

/// @brief 코어가 사용하는 진단 유형에 실제로 수정해야 할 칸의 경로를 붙인다.
fn at(index: usize, cause: Error) -> Error
{
    Error::FieldContext
    {
        cause: Box::new(cause),
        path: FIELDS[index].2,
    }
}

/// @brief 비워 둔 끝 칸은 생략하고 중간 누락과 순서 위반은 원래 입력 순서대로 알린다.
fn frequencies(values: &[&str; FIELDS.len()], [start, stop]: [f64; 2]) -> Result<Vec<Value>>
{
    let mut result = Vec::new();
    let mut previous = None;
    for index in 1..=3
    {
        if values[index].is_empty()
        {
            if index == 1
            {
                return Err(at(index, Error::Schema("방사 기록에는 주파수를 한 개 이상 입력하십시오.")));
            }
            if index == 2 && !values[3].is_empty()
            {
                return Err(at(index, Error::Schema("주파수 3을 쓰려면 주파수 2를 먼저 입력하십시오.")));
            }
            break;
        }

        let number = output_number(values[index], FIELDS[index].2)?;
        let Some(hz) = number.as_f64().filter(|hz| (start..=stop).contains(hz)) else
        {
            return Err(at(index, Error::Schema("해석 대역 안의 주파수를 입력하십시오.")));
        };
        if previous.is_some_and(|last| hz <= last)
        {
            return Err(at(index, Error::Schema("앞 주파수보다 큰 값을 입력하십시오.")));
        }
        previous = Some(hz);
        result.push(number);
    }
    Ok(result)
}

/// @brief 각도 간격은 정수로 입력하고 지원하는 네 값만 적용한다.
fn angle(input: &str, index: usize) -> Result<u64>
{
    let value = input.parse::<u64>()
        .map_err(|_| at(index, Error::Unit("각도 간격을 정수로 입력하십시오.")))?;
    if !matches!(value, 5 | 10 | 15 | 30)
    {
        return Err(at(index, Error::Resource("5°, 10°, 15°, 30° 중 하나를 입력하십시오.")));
    }
    Ok(value)
}

/// @brief 기록을 끄면 숨은 수치를 검사하지 않고 자동 배치일 때는 거리 키를 생략한다.
fn settings(enabled: bool, band: [f64; 2], values: [&str; FIELDS.len()]) -> Result<Option<Value>>
{
    if !enabled
    {
        return Ok(None);
    }
    let values = values.map(str::trim);
    let frequencies = frequencies(&values, band)?;
    let theta = angle(values[4], 4)?;
    let phi = angle(values[5], 5)?;
    let mut request = json!({
        "frequency_hz": frequencies,
        "theta_step_deg": theta,
        "phi_step_deg": phi,
    });
    if !values[6].is_empty()
    {
        let distance = output_number(values[6], FIELDS[6].2)?;
        if distance.as_f64().is_none_or(|mm| mm <= 0. || mm > 150.)
        {
            return Err(at(6, Error::Resource("0 mm보다 크고 150 mm 이하인 거리를 입력하거나 자동 배치를 위해 비우십시오.")));
        }
        request["box_clearance_mm"] = distance;
    }
    Ok(Some(request))
}

//! @brief 입력한 주파수 순서를 유지하여 연구 요청을 만들고 오류의 원래 위치를 찾는다.

use super::{LOSS, RECORD_FIELDS, RESIDUAL};
use super::super::{ghz_to_hz, output_number};
use serde_json::{Value, json};
use tracewave_core::{Error, Result};

/// @brief 첫 칸은 필수이며 비어 있는 선택 칸은 네이티브 요청 배열에서만 생략한다.
fn frequency_slots<'a>(inputs: [&'a str; 3]) -> impl Iterator<Item = usize> + 'a
{
    (0..inputs.len()).filter(move |&index| index == 0 || !inputs[index].trim().is_empty())
}

/// @brief 코어의 주파수 인덱스는 빈 선택 칸을 건너뛴 순서이고 숫자 변환 오류는 원래 칸 번호다.
pub(super) fn error_field(path: &str, frequencies: [&str; 3]) -> Option<usize>
{
    if path == LOSS
    {
        return Some(6);
    }
    let index = RECORD_FIELDS.iter().position(|(_, _, key)| *key == path)?;
    if index < frequencies.len()
    {
        return Some(frequency_slots(frequencies).nth(index).unwrap_or(index));
    }
    Some(index)
}

/// @brief 원거리장과 손실 입력 변환이 모두 성공한 뒤 두 출력 설정만 교체한다.
pub(super) fn apply(settings: &mut Value, radiation: Option<[&str; 6]>, residual: Option<&str>) -> Result<()>
{
    let destination = settings.as_object_mut().ok_or(Error::Integrity("연구의 해석 조건 원문이 없습니다."))?;
    let far = radiation.map(radiation_request).transpose()?;
    let loss = residual.map(|value| output_number(value, RESIDUAL)).transpose()?;
    if let Some(request) = far
    {
        destination.insert("radiation".to_owned(), request);
    }
    else
    {
        destination.remove("radiation");
    }
    if let Some(value) = loss
    {
        destination.insert("power_balance".to_owned(), json!({"max_relative_residual":value}));
    }
    else
    {
        destination.remove("power_balance");
    }
    Ok(())
}

/// @brief 입력 순서대로 GHz를 Hz로 환산하고 자동 이격 거리는 원문에 추가하지 않는다.
fn radiation_request(inputs: [&str; 6]) -> Result<Value>
{
    let mut frequencies = Vec::with_capacity(3);
    for index in frequency_slots([inputs[0], inputs[1], inputs[2]])
    {
        let path = RECORD_FIELDS[index].2;
        frequencies.push(ghz_to_hz(output_number(inputs[index], path)?, path)?);
    }
    let step = |index: usize|
    {
        inputs[index].trim().parse::<u64>().map_err(|_| Error::FieldContext
        {
            cause: Box::new(Error::Unit("각도 간격을 정수로 입력하십시오.")),
            path: RECORD_FIELDS[index].2,
        })
    };
    let mut request = json!({"frequency_hz":frequencies, "theta_step_deg":step(3)?, "phi_step_deg":step(4)?});
    let distance = inputs[5].trim();
    if !distance.is_empty()
    {
        request["box_clearance_mm"] = output_number(distance, RECORD_FIELDS[5].2)?;
    }
    Ok(request)
}

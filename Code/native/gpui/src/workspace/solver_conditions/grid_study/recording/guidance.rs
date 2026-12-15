//! @brief 연구 기록의 오류 경로를 입력한 칸과 단위에 맞는 교정 문장으로 바꾼다.

use super::{LOSS, request};
use super::super::as_ghz;
use serde_json::Value;
use tracewave_core::Error;

/// @brief 숫자 변환 오류에는 화면 번호를, 코어 검사 결과에는 빈칸을 제외한 표본 순서를 적용한다.
pub(in super::super) fn correction(error: &Error, frequencies: [&str; 3], settings: Option<&Value>)
    -> Option<(usize, String)>
{
    let Error::FieldContext { path, cause } = error else
    {
        return None;
    };
    let index = request::error_field(path, frequencies)?;
    let text = match index
    {
        0..=2 if matches!(cause.as_ref(), Error::Unit(_)) =>
        {
            if index == 0
            {
                "주파수 1에 GHz 단위의 숫자를 입력하세요.".to_owned()
            }
            else
            {
                format!("주파수 {}에 GHz 단위의 숫자를 입력하거나 칸을 비우세요.", index + 1)
            }
        }
        0..=2 if matches!(cause.as_ref(), Error::Schema(_)) =>
        {
            frequency_hint(index, frequencies, settings?)
        }
        3 => "극각 간격을 5°, 10°, 15°, 30° 중에서 선택해 숫자로 입력하세요.".to_owned(),
        4 => "방위각 간격을 5°, 10°, 15°, 30° 중에서 선택해 숫자로 입력하세요.".to_owned(),
        5 => "거리는 0 mm보다 크고 150 mm 이하로 입력하세요. 비우면 자동으로 계산합니다.".to_owned(),
        6 if *path == LOSS && matches!(cause.as_ref(), Error::Unsupported(_)) =>
        {
            "독립 손실 적분은 아직 지원하지 않습니다. 유전체와 도체 손실 기록을 해제한 뒤 계획을 확인하세요.".to_owned()
        }
        6 if matches!(cause.as_ref(), Error::Unit(_)) => "최대 상대 잔차에 숫자를 입력하세요.".to_owned(),
        _ => return None,
    };
    Some((index, text))
}

/// @brief 대역 끝값과 앞서 채운 칸을 알려 주되 입력값을 반올림하거나 자동 정렬하지 않는다.
fn frequency_hint(index: usize, frequencies: [&str; 3], settings: &Value) -> String
{
    let band = &settings["frequency_hz"];
    let start = as_ghz(&band["start"]);
    let stop = as_ghz(&band["stop"]);
    let number = index + 1;
    if let Some(previous) = (0..index).rev().find(|&i| !frequencies[i].trim().is_empty())
    {
        let earlier = previous + 1;
        let samples = &settings["radiation"]["frequency_hz"];
        let position = frequencies[..index].iter().filter(|value| !value.trim().is_empty()).count();
        if samples[position - 1].as_f64() == band["stop"].as_f64()
        {
            return format!("주파수 {earlier}의 값이 대역 상한 {stop} GHz입니다. 앞 값을 낮추거나 주파수 {number} 칸을 비우세요.");
        }
        format!("주파수 {number}에 {start}~{stop} GHz 범위에서 주파수 {earlier}보다 큰 값을 입력하거나 칸을 비우세요.")
    }
    else
    {
        format!("주파수 {number}에 {start}~{stop} GHz 범위의 값을 입력하세요.")
    }
}

//! @brief 종이 좌표 원문과 마지막 검토값을 구별하고 편집 중인 값을 검사한다.

use super::{Error, Result, Value};

/// @brief 조합 중이거나 검토 직후의 입력과 한 글자라도 달라지면 명시적인 결정을 기다린다.
pub(super) fn pending(reviewed: Option<&str>, input: Option<&str>) -> bool
{
    reviewed.is_some() && input != reviewed
}

/// @brief 자동 배치 좌표도 원래 자릿수대로 돌려놓는다.
pub(super) fn coordinates(item: &Value) -> Result<String>
{
    let value = &item["point_mm"];
    if !value[0].is_number() || !value[1].is_number()
    {
        return Err(Error::Integrity("검토한 치수의 종이 좌표가 없습니다."));
    }
    Ok(format!("{}, {}", value[0], value[1]))
}

/// @brief 두 좌표를 반올림하지 않고 도면의 해당 치수에 허용된 범위와 대조한다.
pub(super) fn point(input: Option<&str>, limits: &Value) -> Result<[f64; 2]>
{
    let text = input.ok_or(Error::Schema("조합 중인 종이 좌표를 먼저 확정하십시오."))?;
    let (x, y) = text.split_once(',').ok_or(Error::Schema("종이 X, Y를 쉼표로 구분하여 입력하십시오."))?;
    let coordinate = |value: &str| value.trim().parse::<f64>().ok().filter(|value| value.is_finite())
        .ok_or(Error::Schema("종이 좌표에는 유한한 밀리미터 숫자가 필요합니다."));
    let point = [coordinate(x)?, coordinate(y)?];
    let [left, bottom, right, top] = [0, 1, 2, 3].map(|i: usize| limits[i].as_f64().unwrap_or(f64::NAN));
    if !(left..=right).contains(&point[0]) || !(bottom..=top).contains(&point[1])
    {
        return Err(Error::Schema("치수 문자가 도면 영역 안에 들어오는 종이 좌표를 입력하십시오."));
    }
    Ok(point)
}

#[cfg(test)]
mod tests;

//! @brief 설치 조건의 변경 원문을 변환하고 코어가 거절한 입력의 위치를 유지한다.

use super::model::{Fields, KEYS, Source, field};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Project, Result};

/// @brief 지수 입력의 언더플로를 실제 영으로 기록하지 않는다. 물리 범위 판정은 코어가 담당한다.
fn quantity(text: &str, unit: &str) -> Result<Value>
{
    let text = text.trim();
    let number = text.parse::<f64>().ok().filter(|value| value.is_finite())
        .ok_or(Error::Unit("온도와 습도는 단위를 제외한 유한한 수로 입력하십시오."))?;
    if number == 0.0 && text.split(['e', 'E']).next().is_some_and(|mantissa|
        mantissa.bytes().any(|digit| matches!(digit, b'1'..=b'9')))
    {
        return Err(Error::Unit("입력 수치가 너무 작아 영과 구별할 수 없습니다."));
    }
    Ok(json!({"number": number, "unit": unit}))
}

/// @brief 필드별 재검사와 전체 변경 검토에 동일한 변환과 코어 검사를 사용한다.
pub(super) fn checked_value(source: &Source, key: &'static str, entered: &str) -> Result<Value>
{
    let value = match key
    {
        "name" => json!(entered),
        "reason" if entered.trim().is_empty() =>
        {
            return Err(Error::Schema("설치 조건의 변경 사유를 입력하십시오."));
        }
        "reason" => json!(entered),
        _ if entered.is_empty() => Value::Null,
        _ =>
        {
            let row = field(&source.report, key).ok_or(Error::Schema("설치 조건 필드가 없습니다."))?;
            match row["unit"].as_str()
            {
                Some(unit) => quantity(entered, unit)?,
                None => json!(entered),
            }
        }
    };
    Project::check_desktop_installation_field(key, &value)?;
    Ok(value)
}

/// @brief 진단 문구의 언어와 관계없이 실제 입력 키를 사용해 수정할 칸을 찾는다.
fn at_input(source: &Source, key: &'static str, entered: &str) -> Result<Value>
{
    checked_value(source, key, entered).map_err(|cause| Error::FieldContext
    {
        path: key,
        cause: Box::new(cause),
    })
}

impl Fields
{
    /// @brief 원래 미정이거나 값이 그대로인 조건은 출처까지 유지하고 지운 값만 null로 보낸다.
    pub(super) fn changes(&self, source: &Source) -> Result<Value>
    {
        let mut changes = Map::new();
        for key in KEYS
        {
            let entered = &self.values[key];
            if entered != &source.fields.values[key]
            {
                changes.insert(key.to_owned(), at_input(source, key, entered)?);
            }
        }
        if changes.is_empty()
        {
            return Err(Error::Conflict("시나리오 이름 또는 설치 조건을 변경하십시오."));
        }
        at_input(source, "reason", &self.reason)?;
        Ok(Value::Object(changes))
    }
}

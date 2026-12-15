//! @brief 설치 상태의 입력 단위와 기존 기록의 출처를 확인한다.

use super::{CONDITIONS, Error, FIELDS, Project, Result, Value, text};

/// @brief 시나리오 이름은 기존 편집과 같은 길이로 검사한다.
pub(super) fn name(value: &Value) -> Result<&str>
{
    text(value, 128)
}

/// @brief 검토와 저장 모두 변경 사유 원문을 기준으로 검사한다.
pub(super) fn reason(value: &Value) -> Result<&str>
{
    text(value, 512)
}

impl Project
{
    /// @brief 입력 위치를 유지하는 데 쓰는 단일 설치 조건 검사다. 개정과 원본을 읽거나 수정하지 않는다.
    /// @param key 설치 조건 키 또는 이름과 변경 사유를 가리키는 name, reason이다.
    /// @param value 검토 명령과 같은 형식의 값이다. 설치 조건의 미정값은 null이다.
    pub fn check_desktop_installation_field(key: &str, value: &Value) -> Result<()>
    {
        match key
        {
            "name" => name(value).map(|_| ()),
            "reason" => reason(value).map(|_| ()),
            _ => check_value(key, value),
        }
    }
}

/// @brief 공란 대신 명시적인 null만 미정으로 인정하고, 수량은 지정 단위의 유한한 값만 허용한다.
pub(super) fn check_value(key: &str, value: &Value) -> Result<()>
{
    let (_, _, unit) = FIELDS.iter().find(|field| field.0 == key)
        .ok_or(Error::Schema("설치 조건에 등록되지 않은 항목입니다."))?;
    if value.is_null()
    {
        return Ok(());
    }
    let Some(unit) = unit else
    {
        text(value, 512)?;
        return Ok(());
    };
    let quantity = value.as_object().is_some_and(|fields|
    {
        fields.len() == 2 && fields.contains_key("number") && fields.contains_key("unit")
    });
    if !quantity || value["unit"].as_str() != Some(*unit)
    {
        return Err(Error::Unit("주변 온도는 degC, 습도는 % 단위로 입력하십시오."));
    }
    let number = value["number"].as_f64().filter(|number| number.is_finite())
        .ok_or(Error::Unit("온도와 습도는 유한한 수여야 합니다."))?;
    if key == "temperature" && number < -273.15
    {
        return Err(Error::Unit("주변 온도는 -273.15 degC 이상이어야 합니다."));
    }
    if key == "humidity" && !(0.0..=100.0).contains(&number)
    {
        return Err(Error::Unit("습도는 0% 이상 100% 이하여야 합니다."));
    }
    Ok(())
}

/// @brief 조건이 없던 행을 그대로 허용한다. 저장된 조건의 손상은 미정과 구분한다.
pub(crate) fn validate_scenario(row: &Value) -> Result<()>
{
    let Some(original) = row.get(CONDITIONS) else
    {
        return Ok(());
    };
    check_fields(original)
}

/// @brief 이전 형식과 시나리오별 확장에 같은 수량과 출처 규칙을 적용한다.
pub(super) fn check_fields(original: &Value) -> Result<()>
{
    let fields = original.as_object().ok_or(Error::Schema("설치 조건 원본은 객체여야 합니다."))?;
    for (key, entry) in fields
    {
        let complete = entry.as_object().is_some_and(|values|
        {
            values.len() == 2 && values.contains_key("value") && values.contains_key("source_refs")
        });
        if !complete
        {
            return Err(Error::Schema("설치 조건 원본의 값과 출처가 필요합니다."));
        }
        check_value(key, &entry["value"])?;
        let refs = entry["source_refs"].as_array()
            .filter(|refs| (1..=128).contains(&refs.len()))
            .ok_or(Error::Schema("설치 조건의 입력 출처 목록이 유효하지 않습니다."))?;
        for source in refs
        {
            if !source.as_str().is_some_and(|source| !source.trim().is_empty() && !source.contains('\0'))
            {
                return Err(Error::Schema("설치 조건의 입력 출처가 유효하지 않습니다."));
            }
        }
    }
    Ok(())
}

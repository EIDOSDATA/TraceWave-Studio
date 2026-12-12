//! @brief 결과에 기록된 포트 기준면과 주파수별 기준 임피던스의 미정 여부를 구분한다.

use serde_json::Value;

#[cfg(test)]
mod tests;

/// @brief 복소 임피던스 쌍이 모든 주파수와 포트에서 비어 있으면 미정으로 취급한다.
pub(super) fn known_impedance(value: &Value) -> &Value
{
    if value.as_array().is_some_and(|rows| rows.iter().all(|row|
    {
        row.as_array().is_some_and(|ports| ports.iter().all(Value::is_null))
    }))
    {
        return &Value::Null;
    }
    value
}

/// @brief 같은 위치가 함께 비어 있어도 모든 급전의 기준이 일치한다고 단정하지 않는다.
/// @details 서로 다른 기록은 원래 차이를 유지하고 일부만 채운 기록은 표시값을 보존한다.
pub(super) fn has_unresolved_reference(field: &str, value: &Value) -> bool
{
    let Some(entries) = value.as_array() else
    {
        return false;
    };
    match field
    {
        "reference_planes" => entries.iter().any(|item| item.is_null() || item == "unknown"),
        "z0_ohm" => entries.iter().any(|row|
        {
            row.as_array().is_some_and(|ports| ports.iter().any(Value::is_null))
        }),
        _ => false,
    }
}

//! @brief 봉인한 주파수 객체와 이전 형식의 주파수 벡터를 원문 손실 없이 해석한다.

use crate::{Error, Result, canonical_hash};
use serde_json::{Value, json};

/// @brief 이전 자료에 벡터만 있다면 표본을 그대로 사용하고 생성 방식은 미정으로 남긴다.
pub(super) fn recorded_band(band: &Value) -> Option<Value>
{
    if band["start"].is_number() && band["stop"].is_number() && band["count"].as_u64().is_some()
    {
        return Some(band.clone());
    }
    let points = band.as_array().filter(|points| !points.is_empty() && points.iter().all(Value::is_number))?;
    Some(json!({"start":points.first()?,"stop":points.last()?,"count":points.len(),"points":points,"recorded_only":true}))
}

/// @brief 비교 표시만 제거하고 이전 형식에서 얻은 표본 순서와 원래 수치를 유지한다.
pub(super) fn reusable_band(mut recorded: Value) -> Value
{
    if let Some(band) = recorded.as_object_mut()
    {
        band.remove("recorded_only");
    }
    recorded
}

/// @brief 보존 명령의 대역이 원래 객체 또는 그 벡터로부터 정확히 복원되는지 확인한다.
pub(super) fn verify_original_band(band: &Value, digest: &str) -> Result<()>
{
    if canonical_hash(band)? == digest
    {
        return Ok(());
    }
    if let Some(points) = band.get("points").filter(|points| points.is_array())
        && canonical_hash(points)? == digest
        && recorded_band(points).map(reusable_band).as_ref() == Some(band)
    {
        return Ok(());
    }
    Err(Error::Integrity("과거 해석 주파수 대역이 보존 명령의 원문 해시와 다릅니다."))
}

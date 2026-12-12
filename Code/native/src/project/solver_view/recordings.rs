//! @brief 봉인하지 않은 기록과 봉인 후 원본을 읽을 수 없는 경우를 구별한다.

use super::{Error, Project, RadiationObservations, Result, Uuid, Value};

#[cfg(test)]
mod tests;

/// @brief 기록 종류는 봉인한 선언으로 정하고 실제 원본은 해당 조회에서 검증한다.
pub(super) fn declared<'a>(manifest: &'a Value, key: &str) -> Result<Option<&'a Value>>
{
    match manifest.get(key)
    {
        None | Some(Value::Null) => Ok(None),
        Some(value) if value.is_object() => Ok(Some(value)),
        Some(_) => Err(Error::Integrity("봉인한 해석의 기록 선언이 객체 형식이 아닙니다.")),
    }
}

impl Project
{
    /// @brief 작업 참조가 유실돼도 기록 선언을 유지하여 선택 시 원본 오류를 전달한다.
    pub(in crate::project) fn solver_recordings(&self, id: Uuid) -> Result<(bool, bool)>
    {
        let job = self.completed_solver_job(id)?;
        let manifest: Value = serde_json::from_slice(&self.read_solver_manifest(job)?)?;
        let fields = declared(&manifest, "field_recording")?;
        let radiation = declared(&manifest, "radiation_recording")?;
        Ok((fields.is_some(), radiation.is_some()))
    }

    /// @brief 방사 기록을 선언하지 않은 경우에만 전력 표의 미기록 상태를 반환한다.
    pub(in crate::project) fn solver_power_metrics(&self, id: Uuid) -> Result<Option<(RadiationObservations, Value)>>
    {
        let job = self.completed_solver_job(id)?;
        let manifest: Value = serde_json::from_slice(&self.read_solver_manifest(job)?)?;
        if declared(&manifest, "radiation_recording")?.is_none()
        {
            return Ok(None);
        }
        let evidence = self.solver_radiation_evidence(id)?;
        Ok(Some((evidence.observations, evidence.reference)))
    }
}

//! @brief 공개 결과 목록은 그대로 두고 본창에서만 RF 검증용 작업과 실행의 출처를 복원한다.

use super::{Error, Job, Operation, Project, Result, Uuid, Value, canonical_hash, json};

mod history;
mod input;
mod reference;
pub use reference::DesktopReferenceSource;
#[cfg(test)]
mod tests;

/// @brief 실행한 원래 캠페인, 고정 사례 및 단계의 소유 식별자다. 판정이나 실측 결과는 포함하지 않는다.
#[derive(Clone, Debug, PartialEq)]
pub struct DesktopRfSource
{
    pub campaign: Uuid,
    pub name: String,
    pub case_id: String,
    pub grid_mm: f64,
    pub phase: String,
    pub revision: Uuid,
    pub job: Uuid,
    pub run: Uuid,
}

impl Project
{
    /// @brief 대기·취소·실패 등 게시 결과가 없는 작업도 등록한 ID로 검증한다.
    pub fn desktop_rf_job(&self, job: Uuid) -> Result<Option<DesktopRfSource>>
    {
        self.rf_source(|entry| entry.id == job)
    }

    /// @brief 결과 목록의 실행 ID로 조회한다. 생성 순번 또는 화면의 행 번호에 의존하지 않는다.
    pub fn desktop_rf_run(&self, run: Uuid) -> Result<Option<DesktopRfSource>>
    {
        self.rf_source(|entry| entry.run_id == run)
    }

    /// @brief 일반 작업은 검증 계획을 열지 않는다. 중복되거나 연결이 끊긴 검증 작업은 일반 해석으로 내리지 않는다.
    fn rf_source(&self, matches: impl Fn(&Job) -> bool) -> Result<Option<DesktopRfSource>>
    {
        let Some((&key, job)) = self.state.jobs.iter().find(|(_, entry)| matches(entry)) else
        {
            return Ok(None);
        };
        if self.state.jobs.iter().any(|(other, entry)| *other != key && (job.id == entry.id || job.run_id == entry.run_id))
        {
            return Err(Error::Integrity("작업 ID 또는 실행 ID가 중복되어 출처를 구분할 수 없습니다."));
        }
        let Some((&id, owner)) = self.state.rf_validations.iter().find(|(_, campaign)| campaign.owns_job(key)) else
        {
            self.check_unindexed_rf(job)?;
            return Ok(None);
        };
        let (plan, jobs) = self.verified_rf_phases(id)?;
        let row = jobs.iter().find(|row| row["job_id"] == json!(job.id))
            .ok_or(Error::Integrity("캠페인에 해당 작업이 등록되지 않았습니다."))?;
        self.rf_phase_source(job, owner, &plan, row).map(Some)
    }

    /// @brief 단건 조회와 종료 이력에서 같은 단계의 원본 입력과 고정 격자를 대조한다.
    fn rf_phase_source(&self, job: &Job, owner: &super::rf_validation::Campaign, plan: &Value, row: &Value)
        -> Result<DesktopRfSource>
    {
        let case_id = row["case_id"].as_str().ok_or(Error::Integrity("검증 사례 ID가 없습니다."))?;
        let phase = row["phase"].as_str().ok_or(Error::Integrity("검증 작업의 단계가 없습니다."))?;
        let case = plan["cases"].as_array().into_iter().flatten().find(|case| case["case_id"] == case_id)
            .ok_or(Error::Integrity("검증 사례의 고정 조건이 없습니다."))?;
        let grid_mm = case["grid_mm"].as_f64().filter(|value| value.is_finite() && *value > 0.0)
            .ok_or(Error::Integrity("RF 검증 사례의 격자 간격이 올바르지 않습니다."))?;
        let revision = serde_json::from_value(plan["revision_id"].clone())?;
        input::verify(self, job, plan, case, revision)?;
        Ok(DesktopRfSource
        {
            campaign: owner.id,
            name: owner.name.clone(),
            case_id: case_id.to_owned(),
            grid_mm,
            phase: phase.to_owned(),
            revision,
            job: job.id,
            run: job.run_id,
        })
    }
}

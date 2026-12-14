//! @brief 공개 단독 참조와 캠페인의 고정 사례를 한 화면에서 구분한다.

use super::{DesktopRfSource, Error, Job, Operation, Project, Result, Uuid, Value, json};
use crate::solver::{NATIVE_REFERENCE_PROFILE, prepare_native_plan};

mod inputs;

/// @brief 등록된 캠페인만 소유 ID를 가지며 단독 참조에는 임의의 캠페인을 만들지 않는다.
#[derive(Clone, Debug, PartialEq)]
pub struct DesktopReferenceSource
{
    pub campaign: Option<Uuid>,
    pub name: String,
    pub case_id: String,
    pub grid_mm: f64,
    pub phase: String,
    pub revision: Uuid,
    pub job: Uuid,
    pub run: Uuid,
}

impl From<DesktopRfSource> for DesktopReferenceSource
{
    /// @brief 등록 시 입력한 이름, 사례와 식별자를 그대로 사용한다.
    fn from(source: DesktopRfSource) -> Self
    {
        Self
        {
            campaign: Some(source.campaign),
            name: source.name,
            case_id: source.case_id,
            grid_mm: source.grid_mm,
            phase: source.phase,
            revision: source.revision,
            job: source.job,
            run: source.run,
        }
    }
}

impl Project
{
    /// @brief 작업 ID로 조회한다. 캠페인 소유권을 먼저 확인해 손상된 등록을 단독으로 바꾸지 않는다.
    pub fn desktop_reference_job(&self, id: Uuid) -> Result<Option<DesktopReferenceSource>>
    {
        if let Some(source) = self.desktop_rf_job(id)?
        {
            return Ok(Some(source.into()));
        }
        self.standalone_reference(|job| job.id == id)
    }

    /// @brief 차트의 실행 ID와 작업 목록에서 같은 봉인 근거를 사용한다.
    pub fn desktop_reference_run(&self, id: Uuid) -> Result<Option<DesktopReferenceSource>>
    {
        if let Some(source) = self.desktop_rf_run(id)?
        {
            return Ok(Some(source.into()));
        }
        self.standalone_reference(|job| job.run_id == id)
    }

    /// @brief 저장 개정이 바뀐 뒤에도 계획이 참조한 당시의 개정과 고정 격자를 확인한다.
    fn standalone_reference(&self, matches: impl Fn(&Job) -> bool) -> Result<Option<DesktopReferenceSource>>
    {
        let Some(job) = self.state.jobs.values().find(|job| matches(job)) else
        {
            return Ok(None);
        };
        let Some((plan, phase)) = inputs::resolve(self, job)? else
        {
            return Ok(None);
        };
        let snapshot = &plan["snapshot"];
        let revision = serde_json::from_value(snapshot["revision_id"].clone())?;
        if job.revision.is_some_and(|id| id != revision) || self.frozen_source(snapshot)? != plan["source_semantics"]
        {
            return Err(Error::Integrity("단독 참조 실행의 기준 개정 또는 봉인 원본이 다릅니다."));
        }
        prepare_native_plan(plan)?;
        let grid_mm = plan["case"]["mesh"]["interior_grid_mm"].as_f64()
            .ok_or(Error::Integrity("고정 참조의 격자 간격이 없습니다."))?;
        Ok(Some(DesktopReferenceSource
        {
            campaign: None,
            name: "고정 PEC 다이폴".to_owned(),
            case_id: "pec-dipole-nf2ff".to_owned(),
            grid_mm,
            phase: phase.to_owned(),
            revision,
            job: job.id,
            run: job.run_id,
        }))
    }
}

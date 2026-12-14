//! @brief 전체 개정의 해석과 재후처리를 작업 소유자에 따라 나눈다.

use super::{DesktopRfSource, Error, Operation, Project, Result, Uuid};
use crate::jobs::Job;
use crate::project::job_monitor::Registrations;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

impl Project
{
    /// @brief 게시 결과가 없는 실행도 포함한다. 같은 초에 접수한 작업은 작업 목록처럼 ID 순으로 놓는다.
    pub fn desktop_rf_attempts(&self) -> Result<Vec<DesktopRfSource>>
    {
        let mut attempts = self.desktop_runs_by_source()?.into_iter().filter_map(|(job, source)|
        {
            source.map(|source| (job.accepted_at, source))
        }).collect::<Vec<_>>();
        attempts.sort_unstable_by_key(|(time, source)| (Reverse(*time), source.job));
        Ok(attempts.into_iter().map(|(_, source)| source).collect())
    }

    /// @brief 캠페인마다 정의와 단계 연결을 한 번 확인한 뒤 실제 실행만 분류한다.
    /// @return 일반 설계 실행은 출처가 없으며 누락·중복·손상된 등록은 오류로 돌려준다.
    pub(in crate::project) fn desktop_runs_by_source(&self) -> Result<Vec<(&Job, Option<DesktopRfSource>)>>
    {
        let mut jobs = BTreeMap::new();
        let mut runs = BTreeSet::new();
        for (key, job) in &self.state.jobs
        {
            if jobs.insert(job.id, (key, job)).is_some() || !runs.insert(job.run_id)
            {
                return Err(Error::Integrity("작업 ID 또는 실행 ID가 중복되어 출처를 구분할 수 없습니다."));
            }
        }

        let mut attempts = Vec::new();
        for (&id, owner) in &self.state.rf_validations
        {
            let (plan, phases) = self.verified_rf_phases(id)?;
            for row in phases
            {
                let job_id: Uuid = serde_json::from_value(row["job_id"].clone())?;
                let (_, job) = jobs.remove(&job_id)
                    .ok_or(Error::Integrity("검증 작업의 고유한 소유자를 확인할 수 없습니다."))?;
                if matches!(job.operation, Operation::SolverRun { .. })
                {
                    let source = self.rf_phase_source(job, owner, &plan, &row)?;
                    attempts.push((job, Some(source)));
                }
            }
        }
        let references = Registrations::read(self);
        for (key, job) in jobs.into_values()
        {
            if matches!(job.operation, Operation::SolverRun { .. })
            {
                self.check_unindexed_rf(job)?;
                if references.is_reference(key, job)
                {
                    continue;
                }
                attempts.push((job, None));
            }
        }
        Ok(attempts)
    }
}

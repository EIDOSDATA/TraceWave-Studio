//! @brief 고정 RF 검증과 분리해 저장 개정과 과거 개정의 설계 해석 기록을 읽는다.

use super::{DesktopSolverAttempt, Operation, Project, Result, Reverse, Uuid, active, attempt, published_run};

impl Project
{
    /// @brief 저장 조건이 없어도 조회할 실행이 있는지 파일을 열지 않고 확인한다.
    pub fn desktop_has_solver_runs(&self) -> bool
    {
        self.state.jobs.values().any(|job| matches!(job.operation, Operation::SolverRun { .. }))
    }

    /// @brief 저장 개정의 설계 실행 중 진행 중인 작업을 우선하고 이후의 계획·준비는 제외한다.
    pub fn desktop_design_attempt(&self, saved: Uuid) -> Result<Option<DesktopSolverAttempt>>
    {
        let mut runs = self.desktop_runs_by_source()?.into_iter().filter_map(|(job, source)|
        {
            source.is_none().then_some(job)
        }).collect::<Vec<_>>();
        runs.sort_unstable_by_key(|job| Reverse((active(job), job.accepted_at, job.id)));
        let selected = runs.into_iter().find(|job| self.desktop_input_revision(job) == Some(saved));
        Ok(selected.map(|job| attempt(job, Some(saved))))
    }

    /// @brief 저장 개정과 다른 입력에서 결과까지 게시한 최근 설계 실행을 작업 목록 순서로 찾는다.
    pub fn desktop_past_design_attempt(&self, saved: Uuid) -> Result<Option<DesktopSolverAttempt>>
    {
        let mut runs = self.desktop_runs_by_source()?.into_iter().filter_map(|(job, source)|
        {
            (source.is_none() && published_run(job).is_some()).then_some(job)
        }).collect::<Vec<_>>();
        runs.sort_unstable_by_key(|job| (Reverse(job.accepted_at), job.id));
        Ok(runs.into_iter().find_map(|job|
        {
            let input = self.desktop_input_revision(job)?;
            (input != saved).then(|| attempt(job, Some(input)))
        }))
    }
}

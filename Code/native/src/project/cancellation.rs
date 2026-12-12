//! @brief 재시작 직후 대기하던 취소보다 먼저 게시한 결과의 상태를 복구한다.

use super::{Operation, Project, Result, Uuid};

#[cfg(test)]
mod tests;

impl Project
{
    /// @brief 실행 중인 작업자는 건드리지 않고 저장한 해당 작업의 게시 근거만 확인한다.
    pub(super) fn recover_before_cancel(&mut self, id: Uuid, now: i64) -> Result<()>
    {
        let Some((&key, job)) = self.state.jobs.iter().find(|(_, job)| job.id == id) else
        {
            return Ok(());
        };
        if self.active_cad.is_none() && job.operation.uses_cad_worker()
        {
            self.recover_published_cad(key, now)?;
        }
        else if self.active_solver.is_none() && matches!(job.operation, Operation::SolverRun { .. })
        {
            self.recover_published_solver(key, now)?;
        }
        Ok(())
    }
}

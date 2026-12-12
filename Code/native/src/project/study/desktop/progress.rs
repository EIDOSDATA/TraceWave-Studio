//! @brief 격자 연구의 준비와 실행 시도를 순서대로 조회하고 동일 후보의 봉인 참조를 대조한다.

use super::{Error, Project, Result, Uuid, Value, json};
use crate::project::Operation;
use crate::project::study::StudyCase;
use std::collections::BTreeSet;

#[cfg(test)]
mod tests;

impl Project
{
    /// @brief 취소·중단 후 재개한 경우에도 첫 시도부터 마지막 시도까지 작업 ID를 보존한다.
    fn study_attempts(&self, case: &StudyCase, revision: Uuid, seen: &mut BTreeSet<Uuid>) -> Result<Vec<Value>>
    {
        let mut attempts = Vec::with_capacity(case.attempts.len());
        for owner in &case.attempts
        {
            let job = self.state.jobs.get(owner).ok_or(Error::Integrity("연구 시도에 대응하는 작업 기록이 없습니다."))?;
            if !seen.insert(job.id) || job.revision != Some(revision)
            {
                return Err(Error::Integrity("연구 시도가 중복되거나 봉인한 개정이 다릅니다."));
            }
            let phase = match &job.operation
            {
                Operation::SolverPrepare { analysis_plan, .. } if *analysis_plan == case.analysis_plan => "prepare",
                Operation::SolverRun { prepared_plan, .. } if Some(prepared_plan) == case.prepared_plan.as_ref() => "solve",
                _ => return Err(Error::Integrity("연구 시도의 계획과 후보의 봉인 참조가 다릅니다.")),
            };
            attempts.push(json!({
                "job_id":job.id, "run_id":job.run_id, "phase":phase, "state":job.state(), "event_count":job.events.len()
            }));
        }
        Ok(attempts)
    }

    /// @brief 봉인한 개정과 현재 저장 개정을 구분하고 후보별 단계와 작업 이력을 돌려준다.
    pub fn desktop_study_progress(&self, id: Uuid) -> Result<Value>
    {
        let study = self.state.studies.get(&id).ok_or(Error::MissingArtifact("현재 프로젝트의 연구를 찾을 수 없습니다."))?;
        let revision: Uuid = serde_json::from_value(study.snapshot["revision_id"].clone())?;
        let mut seen = BTreeSet::new();
        let mut cases = Vec::with_capacity(study.cases.len());
        for case in &study.cases
        {
            let attempts = self.study_attempts(case, revision, &mut seen)?;
            let last = attempts.last();
            if let (Some(result), Some(job)) = (case.result_id, last)
                && (job["phase"] != "solve" || job["state"] != "completed" || job["run_id"] != json!(result))
            {
                return Err(Error::Integrity("완료한 연구 결과가 후보의 마지막 해석 시도와 다릅니다."));
            }
            let stage = |phase: &str, done: bool|
            {
                if done
                {
                    return "completed";
                }
                last.filter(|job| job["phase"] == phase)
                    .and_then(|job| job["state"].as_str()).unwrap_or("queued")
            };
            cases.push(json!({
                "grid_mm":case.grid_mm,"prepare":stage("prepare", case.prepared_plan.is_some()),
                "solve":stage("solve", case.result_id.is_some()),"result_id":case.result_id,
                "attempt_count":attempts.len(),"job_id":last.map(|job| &job["job_id"]),"attempts":attempts
            }));
        }
        let current = study.current_job.and_then(|key| self.state.jobs.get(&key));
        if let Some(owner) = study.current_job
            && (current.is_none() || !study.cases.iter().any(|case| case.attempts.last() == Some(&owner)))
        {
            return Err(Error::Integrity("현재 연구 작업이 후보의 실행 이력에 없습니다."));
        }
        Ok(json!({
            "study_id":id,"name":study.name,"state":study.state,"active":study.state.active(),"snapshot":study.snapshot,
            "message":study.message,"cases":cases,"current_job":current.map(|job| job.id),
            "current_events":current.map(|job| job.events.len()),"current_revision":self.saved_revision(),
            "source_revision":revision,"source_revision_matches_current":revision == self.saved_revision()
        }))
    }
}

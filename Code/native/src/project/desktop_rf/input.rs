//! @brief 실행 단계에 전달된 봉인 계획의 원래 사례와 등록 스냅샷을 함께 대조한다.

use super::*;

/// @brief 준비 및 해석은 원본 분석 계획까지 거슬러 올라가 같은 사례를 실행했는지 확인한다.
fn analysis(project: &Project, job: &Job, snapshot: &Value) -> Result<Value>
{
    let reference = match &job.operation
    {
        Operation::SolverPlan { plan } => return Ok(plan.clone()),
        Operation::SolverPrepare { analysis_plan, .. } => analysis_plan.clone(),
        Operation::SolverRun { prepared_plan, .. } =>
        {
            let prepared = project.read_solver_artifact(prepared_plan)?;
            if prepared["snapshot"] != *snapshot || prepared["prepared_plan_id"] != prepared_plan["prepared_plan_id"]
            {
                return Err(Error::Integrity("검증 작업의 준비 계획과 등록 스냅샷이 다릅니다."));
            }
            prepared["analysis_plan"].clone()
        }
        _ => return Err(Error::Integrity("RF 검증의 해석 단계가 아닙니다.")),
    };
    let plan = project.read_solver_artifact(&reference)?;
    if plan["plan_id"] != reference["plan_id"]
    {
        return Err(Error::Integrity("검증 작업의 분석 계획 ID가 다릅니다."));
    }
    Ok(plan)
}

/// @brief 독립 참조 격자와 실행 ID를 확인하되 취소한 작업에서 완료 결과를 요구하지 않는다.
pub(super) fn verify(project: &Project, job: &Job, plan: &Value, case: &Value, revision: Uuid) -> Result<()>
{
    let source = analysis(project, job, &plan["snapshot"]).map_err(|error| match error
    {
        Error::Io(error) if error.kind() == std::io::ErrorKind::NotFound =>
        {
            Error::MissingArtifact("RF 검증 작업의 봉인된 해석 계획이 없습니다.")
        }
        error => error,
    })?;
    if job.revision.is_some_and(|id| id != revision) || source["snapshot"] != plan["snapshot"]
        || source["runtime_identity"] != plan["runtime_identity"] || source["case"] != case["fixture"]
        || case["fixture_hash"] != canonical_hash(&source["case"])? || case["settings"]["grid_mm"] != case["grid_mm"]
        || case["group"] != "dipole" || case["settings"]["case"] != "pec-dipole-nf2ff"
    {
        return Err(Error::Integrity("RF 검증의 기준 개정, 고정 격자 또는 실행 환경이 다릅니다."));
    }
    if job.state() == "completed" && matches!(job.operation, Operation::SolverRun { .. })
    {
        let event = job.events.last().ok_or(Error::Integrity("RF 검증 작업의 완료 기록이 없습니다."))?;
        let result = &event["operation_result"];
        if result["artifact_id"] != json!(job.run_id) || result["snapshot"] != plan["snapshot"]
            || !result["normalized_result"].is_object()
        {
            return Err(Error::Integrity("RF 검증 결과가 등록한 실행 또는 입력과 다릅니다."));
        }
    }
    Ok(())
}

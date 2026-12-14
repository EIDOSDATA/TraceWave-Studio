//! @brief 입력 참조로 접수한 계획을 찾아 단독 참조에 한해 봉인 파일과 연결을 검증한다.

use super::{Error, Job, NATIVE_REFERENCE_PROFILE, Operation, Project, Result, Uuid, Value, json};

/// @brief 게시 전 작업에는 결과를 요구하지 않는다.
fn published(job: &Job) -> &Value
{
    job.events.last().map_or(&Value::Null, |event| &event["operation_result"])
}

/// @brief 같은 준비 ID 또는 계획 ID를 두 작업이 사용하면 순서로 추정하지 않는다.
fn unique(project: &Project, matches: impl Fn(&Job) -> bool) -> Result<Option<&Job>>
{
    let mut jobs = project.state.jobs.values().filter(|entry| matches(entry));
    let job = jobs.next();
    if jobs.next().is_some()
    {
        return Err(Error::Integrity("참조 계획을 소유한 작업이 중복됩니다."));
    }
    Ok(job)
}

/// @brief 참조용 실행은 해석이 끝나기 전에도 계획과 준비의 소유 작업을 확인할 수 있어야 한다.
pub(super) fn resolve<'a>(project: &'a Project, job: &'a Job) -> Result<Option<(&'a Value, &'static str)>>
{
    let (prepare, phase) = match &job.operation
    {
        Operation::SolverPlan { .. } => (None, "plan"),
        Operation::SolverPrepare { .. } => (Some(job), "prepare"),
        Operation::SolverRun { prepared_plan, raw_result_id, .. } =>
        {
            let id = prepared_plan["prepared_plan_id"].as_str().and_then(|id| id.parse::<Uuid>().ok());
            let owner = unique(project, |entry| matches!(&entry.operation,
                Operation::SolverPrepare { prepared_id, .. } if Some(*prepared_id) == id))?;
            let phase = match raw_result_id
            {
                None => "solve",
                Some(_) => "postprocess",
            };
            (owner, phase)
        }
        _ => return Ok(None),
    };
    let owner = match prepare.map(|entry| &entry.operation)
    {
        Some(Operation::SolverPrepare { analysis_plan, .. }) => unique(project, |entry| matches!(&entry.operation,
            Operation::SolverPlan { plan } if plan["plan_id"] == analysis_plan["plan_id"]))?,
        _ => Some(job),
    };
    let claimed = published(job)["profile"] == NATIVE_REFERENCE_PROFILE
        || owner.is_some_and(|entry| published(entry)["profile"] == NATIVE_REFERENCE_PROFILE);
    let Some((owner, plan)) = owner.and_then(|entry| match &entry.operation
    {
        Operation::SolverPlan { plan } if plan["analysis_profile"] == NATIVE_REFERENCE_PROFILE => Some((entry, plan)),
        _ => None,
    }) else
    {
        if claimed
        {
            return Err(Error::Integrity("단독 참조의 원래 분석 계획을 찾지 못했습니다."));
        }
        return Ok(None);
    };
    let reference = &published(owner)["analysis_plan"];
    if owner.state() == "completed" && (published(owner)["profile"] != NATIVE_REFERENCE_PROFILE
        || reference["plan_id"] != plan["plan_id"] || project.read_solver_artifact(reference)? != *plan)
    {
        return Err(Error::Integrity("단독 참조 분석 계획이 접수 원본과 다릅니다."));
    }
    if let Some(prepare) = prepare
    {
        if owner.state() != "completed"
        {
            return Err(Error::Integrity("단독 참조의 분석 계획이 아직 게시되지 않았습니다."));
        }
        verify_preparation(project, prepare, plan, reference, job)?;
    }
    Ok(Some((plan, phase)))
}

/// @brief 준비 보고서와 실행에서 같은 계획, 고정 사례와 스냅샷을 사용했는지 대조한다.
fn verify_preparation(project: &Project, prepare: &Job, plan: &Value, reference: &Value, job: &Job) -> Result<()>
{
    let Operation::SolverPrepare { analysis_plan, prepared_id, .. } = &prepare.operation else
    {
        return Err(Error::Integrity("단독 참조의 준비 작업이 없습니다."));
    };
    if analysis_plan != reference
    {
        return Err(Error::Integrity("단독 참조 준비에 전달한 계획이 게시 원본과 다릅니다."));
    }
    if prepare.state() != "completed"
    {
        if job.id == prepare.id
        {
            return Ok(());
        }
        return Err(Error::Integrity("단독 참조의 준비 계획이 아직 게시되지 않았습니다."));
    }
    let input = &published(prepare)["prepared_plan"];
    let prepared = project.read_solver_artifact(input)?;
    if input["prepared_plan_id"] != json!(prepared_id) || prepared["prepared_plan_id"] != json!(prepared_id)
        || prepared["schema"] != "rfad.prepared-plan/0.1" || prepared["validation_state"] != "prepared"
        || prepared["analysis_plan"] != *reference || prepared["snapshot"] != plan["snapshot"]
        || prepared["runtime_identity"] != plan["runtime_identity"]
        || prepared["preparation_artifact"] != published(prepare)["preparation_artifact"]
    {
        return Err(Error::Integrity("고정 참조의 준비 계획과 분석 계획이 일치하지 않습니다."));
    }
    let report = project.read_pcb_preparation_report(&prepared["preparation_artifact"], reference, &plan["snapshot"])?;
    if report["profile"] != NATIVE_REFERENCE_PROFILE || report["runtime_identity"] != plan["runtime_identity"]
        || report["consumption_report"]["consumed_case"] != plan["case"]
    {
        return Err(Error::Integrity("고정 참조 준비 보고서의 사례 또는 실행 환경이 다릅니다."));
    }
    if let Operation::SolverRun { prepared_plan, raw_result_id, .. } = &job.operation
    {
        if prepared_plan != input
        {
            return Err(Error::Integrity("고정 참조 실행에 전달한 준비 계획이 다릅니다."));
        }
        if job.state() == "completed"
        {
            verify_result(project, job, plan, input, *raw_result_id)?;
        }
    }
    Ok(())
}

/// @brief 같은 개정·같은 격자의 다른 실행으로 바꾼 참조도 매니페스트와 대조해 차단한다.
fn verify_result(project: &Project, job: &Job, plan: &Value, input: &Value, raw: Option<Uuid>) -> Result<()>
{
    let result = published(job);
    let manifest: Value = serde_json::from_slice(&project.read_solver_manifest(job)?)?;
    let source = &manifest["provenance"];
    if result["profile"] != NATIVE_REFERENCE_PROFILE || result["artifact_id"] != json!(job.run_id)
        || result["snapshot"] != plan["snapshot"] || !result["normalized_result"].is_object()
        || source["analysis_profile"] != NATIVE_REFERENCE_PROFILE || source["analysis_plan_id"] != plan["plan_id"]
        || source["prepared_plan_id"] != input["prepared_plan_id"] || source["prepared_plan_hash"] != input["content_hash"]
        || source["run_id"] != json!(job.run_id) || source["raw_result_id"] != json!(raw)
        || source["project_id"] != json!(project.id()) || source["revision_id"] != plan["snapshot"]["revision_id"]
        || source["source_hash"] != plan["snapshot"]["content_hash"]
    {
        return Err(Error::Integrity("단독 참조 실행의 원래 계획과 게시 기록이 일치하지 않습니다."));
    }
    Ok(())
}

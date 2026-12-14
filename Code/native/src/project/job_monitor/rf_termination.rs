//! @brief 고정 PEC의 종료 근거는 실행 기록과 같은 격자의 봉인된 원해석에서만 가져온다.

use super::{Error, Job, Operation, Project, Result, Value, json, result};
use crate::project::DesktopReferenceSource;
use crate::solver::{NATIVE_REFERENCE_PROFILE, reference_fixture};

/// @brief 재후처리에는 새 해석 시간이 없으므로 원래 계산의 실제 실행 시간을 함께 표시한다.
pub(super) fn read(project: &Project, job: &Job, manifest: &Value) -> Result<Value>
{
    let (source, case) = verify(project, job, manifest)?;
    let row = &manifest["runs"][0];
    let reused = source.phase == "postprocess";
    let elapsed = if reused
    {
        original_seconds(project, job, &source, row)?
    }
    else
    {
        solve_seconds(row)?
    };
    let termination = &row["termination"];
    Ok(json!({"reused":reused, "runs":[{
        "state":termination["status"], "excited_port":row["excited_port"],
        "timesteps":termination["iterations"], "max_timesteps":case["settings"]["max_timesteps"],
        "target_energy_ratio":termination["target_energy_ratio"], "elapsed_seconds":elapsed
    }]}))
}

/// @brief 게시 결과와 매니페스트가 같은 등록 작업, 준비 계획, 포트 및 검증 격자를 가리키는지 대조한다.
fn verify(project: &Project, job: &Job, manifest: &Value) -> Result<(DesktopReferenceSource, Value)>
{
    let source = project.desktop_reference_job(job.id)?
        .ok_or(Error::Integrity("고정 참조의 원래 해석 계획을 확인할 수 없습니다."))?;
    let Operation::SolverRun { prepared_plan, raw_result_id, .. } = &job.operation else
    {
        return Err(Error::Integrity("고정 RF 해석의 실행 작업이 아닙니다."));
    };
    let provenance = &manifest["provenance"];
    let published = result(job);
    let (phase, mode) = match raw_result_id
    {
        Some(_) => ("postprocess", "postprocess_only"),
        None => ("solve", "solve_and_postprocess"),
    };
    if manifest["schema"] != "tracewave.openems-run/0.1" || manifest["state"] != "completed"
        || published["profile"] != NATIVE_REFERENCE_PROFILE || provenance["analysis_profile"] != NATIVE_REFERENCE_PROFILE
        || provenance["project_id"] != json!(project.id()) || provenance["revision_id"] != json!(source.revision)
        || provenance["run_id"] != json!(source.run) || provenance["source_hash"] != published["snapshot"]["content_hash"]
        || provenance["prepared_plan_id"] != prepared_plan["prepared_plan_id"]
        || provenance["prepared_plan_hash"] != prepared_plan["content_hash"]
        || source.phase != phase || provenance["execution_mode"] != mode || provenance["raw_result_id"] != json!(raw_result_id)
    {
        return Err(Error::Integrity("고정 RF 해석의 종료 기록이 접수한 실행과 다릅니다."));
    }
    let (bytes, reference) = project.read_solver_raw(job, manifest, "case.json")?;
    let case: Value = serde_json::from_slice(&bytes)?;
    let expected = reference_fixture(project.id(), &json!({"case":"pec-dipole-nf2ff", "grid_mm":source.grid_mm}))?;
    if case != expected || provenance["case_sha256"] != reference["sha256"]
    {
        return Err(Error::Integrity("고정 RF 해석의 봉인된 사례가 등록한 격자 또는 입력과 다릅니다."));
    }
    let normalized: Value = serde_json::from_slice(&project.read_solver_output(job.run_id, &published["normalized_result"])?)?;
    let row = &manifest["runs"][0];
    let stop = &row["termination"];
    let settings = &case["settings"];
    if manifest["runs"].as_array().map(Vec::len) != Some(1) || row["excited_port"] != case["port"]["number"]
        || normalized["provenance"] != *provenance || normalized["raw_manifest"]["execution"] != *row
        || normalized["termination"] != *stop || normalized["native_statistics"] != row["statistics"]
        || stop["status"] != "end_criterion_reached" || stop["exact_endcriterion_schedule"] != true
        || stop["target_energy_ratio"] != settings["end_criterion"] || stop["iterations"] != row["statistics"]["iterations"]
        || !stop["iterations"].as_u64().zip(settings["max_timesteps"].as_u64())
            .is_some_and(|(steps, limit)| steps > 0 && steps < limit)
    {
        return Err(Error::Integrity("고정 RF 해석의 포트, 계산 단계 또는 종료 근거가 일치하지 않습니다."));
    }
    Ok((source, case))
}

/// @brief 다른 캠페인이나 다른 격자에서 끝난 작업의 시간을 재사용하지 않는다.
fn original_seconds(project: &Project, job: &Job, source: &DesktopReferenceSource, row: &Value) -> Result<f64>
{
    let Operation::SolverRun { raw_result_id: Some(id), prepared_plan, .. } = &job.operation else
    {
        return Err(Error::Integrity("고정 RF 재후처리의 원래 실행 ID가 없습니다."));
    };
    let original = project.completed_solver_job(*id)?;
    let manifest: Value = serde_json::from_slice(&project.read_solver_manifest(original)?)?;
    let (owner, _) = verify(project, original, &manifest)?;
    let first = &manifest["runs"][0];
    let process = &row["process"];
    if owner.phase != "solve" || owner.campaign != source.campaign || owner.case_id != source.case_id
        || owner.grid_mm != source.grid_mm || owner.revision != source.revision
        || manifest["provenance"]["prepared_plan_id"] != prepared_plan["prepared_plan_id"]
        || manifest["provenance"]["prepared_plan_hash"] != prepared_plan["content_hash"]
        || process["source_run_id"] != json!(id) || process["fdtd_executed"] != false || process["nf2ff_executed"] != false
        || first["statistics"] != row["statistics"] || first["termination"] != row["termination"]
        || first["xml_sha256"] != row["xml_sha256"]
    {
        return Err(Error::Integrity("고정 RF 재후처리와 원래 해석의 실행 또는 종료 기록이 다릅니다."));
    }
    solve_seconds(first)
}

/// @brief 해석기 실행 시간을 읽는다. 원거리장 변환이나 재후처리에 든 시간은 더하지 않는다.
fn solve_seconds(row: &Value) -> Result<f64>
{
    let process = &row["process"];
    process["solve_seconds"].as_f64().filter(|seconds| seconds.is_finite() && *seconds > 0.0
        && process["fdtd_executed"] == true && process["nf2ff_executed"] == true)
        .ok_or(Error::Integrity("고정 RF 해석의 실제 계산 시간을 확인할 수 없습니다."))
}

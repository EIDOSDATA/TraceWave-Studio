//! @brief 개별 검증 단계의 요청과 선행 작업을 연결하고 작업 상태를 판정과 구별한다.

use super::*;
use crate::jobs::Operation;

const ORDER: [&str; 4] = ["plan", "prepare", "solve", "postprocess"];

/// @brief 판정 당시 끝난 작업이 이후 보고서에서 사라지거나 다른 실행으로 바뀌면 최신 판정을 정하지 않는다.
pub(super) fn reported_jobs(state: &State, entry: &Value, plan: &Value, view: &Value,
    previous: &BTreeSet<Uuid>) -> Result<BTreeSet<Uuid>>
{
    let cases = view["cases"].as_array().filter(|rows| Some(rows.len()) == plan["cases"].as_array().map(Vec::len))
        .ok_or(Error::Integrity("판정 시점의 RF 검증 사례 수가 계획과 다릅니다."))?;
    let mut recorded = BTreeSet::new();
    for (index, case) in cases.iter().enumerate()
    {
        let id = case["case_id"].as_str().filter(|id| plan["cases"][index]["case_id"] == *id)
            .ok_or(Error::Integrity("RF 판정의 사례 순서 또는 ID가 다릅니다."))?;
        let phases = case["phase_states"].as_object().filter(|rows| rows.len() <= ORDER.len())
            .ok_or(Error::Integrity("RF 판정 시점의 단계 목록을 확인할 수 없습니다."))?;
        for phase in ORDER.iter().copied().take(phases.len())
        {
            let key = original::identity(&entry["jobs"][id][phase])?;
            let job = state.jobs.get(&key).ok_or(Error::Integrity("RF 판정의 원래 작업이 없습니다."))?;
            let event = job.events.last().ok_or(Error::Integrity("RF 판정의 종료 기록이 없습니다."))?;
            let row = phases.get(phase).ok_or(Error::Integrity("RF 판정에서 선행 단계가 누락됐습니다."))?;
            if !recorded.insert(job.id) || row["job_id"] != json!(job.id) || row["state"] != job.state()
                || row["operation_result"] != event["operation_result"] || row["error"] != event["error"]
            {
                return Err(Error::Integrity("RF 판정의 작업 ID 또는 종료 결과가 다릅니다."));
            }
        }
    }
    if !previous.is_subset(&recorded)
    {
        return Err(Error::Integrity("이전 판정에 있던 실행이 누락됐습니다. 보고서 순서를 확인하세요."));
    }
    Ok(recorded)
}

/// @brief 동일 사례의 앞 단계가 발행한 계획 또는 원시 결과를 사용했는지 확인한다.
fn matches_operation(phase: &str, operation: &Operation, snapshot: &Value, case: &Value, results: &Value) -> bool
{
    match (phase, operation)
    {
        ("plan", Operation::SolverPlan { plan }) =>
        {
            plan["snapshot"] == *snapshot && plan["case"] == case["fixture"]
        }
        ("prepare", Operation::SolverPrepare { analysis_plan, .. }) =>
        {
            analysis_plan.is_object() && *analysis_plan == results["plan"]["analysis_plan"]
        }
        ("solve", Operation::SolverRun { prepared_plan, raw_result_id:None, .. }) =>
        {
            prepared_plan.is_object() && *prepared_plan == results["prepare"]["prepared_plan"]
        }
        ("postprocess", Operation::SolverRun { prepared_plan, raw_result_id:Some(raw), .. }) =>
        {
            prepared_plan.is_object() && *prepared_plan == results["prepare"]["prepared_plan"]
                && json!(raw) == results["solve"]["artifact_id"]
        }
        _ => false,
    }
}

/// @brief 고정 사례별 단계 순서와 실행 소유자를 확인한다. 원래 요청 키나 내부 색인을 화면에 넘기지 않는다.
pub(super) fn verify(path: &Path, header: &DesktopProjectHeader, state: &State, entry: &Value, cases: &[Value])
    -> Result<(Vec<Value>, bool)>
{
    let enrolled = entry["jobs"].as_object().ok_or(Error::Integrity("RF 검증 작업 목록이 없습니다."))?;
    let mut rows = Vec::new();
    let mut active = false;
    let mut seen = BTreeSet::new();
    for (case_id, phases) in enrolled
    {
        let case = cases.iter().find(|case| case["case_id"] == case_id.as_str() && case["blocked_reason"].is_null())
            .ok_or(Error::Integrity("RF 검증 계획에 실행 가능한 해당 사례가 없습니다."))?;
        let count = phases.as_object().map_or(0, |values| values.len());
        if !(1..=ORDER.len()).contains(&count)
        {
            return Err(Error::Integrity("RF 검증 단계 수가 올바르지 않습니다."));
        }
        let mut results = json!({});
        for (offset, phase) in ORDER.iter().copied().take(count).enumerate()
        {
            let key = original::identity(&phases[phase])?;
            let job = state.jobs.get(&key).ok_or(Error::Integrity("RF 검증 단계의 실행 작업이 없습니다."))?;
            let input = json!({"validation_id":entry["id"], "case_id":case_id, "phase":phase});
            if overlaps(state, &key) || state.rf_validation_receipts.contains_key(&key) || !seen.insert(key)
                || state.rf_validations.values().filter(|other| other.owns_job(key)).count() != 1
                || job.request_digest != digest(state.project_id, "advance", &input)?
                || !matches_operation(phase, &job.operation, &entry["snapshot"], case, &results)
            {
                return Err(Error::Integrity("RF 검증 실행의 소유 캠페인, 단계 또는 선행 입력이 다릅니다."));
            }
            let record = records::job(path, header, state, job.id)?;
            if offset + 1 < count && record["state"] != "completed"
            {
                return Err(Error::Integrity("선행 RF 검증 단계가 완료되지 않았습니다."));
            }
            let event = job.events.last().ok_or(Error::Integrity("RF 검증 작업의 마지막 상태가 없습니다."))?;
            let result = &event["operation_result"];
            if result.get("snapshot").is_some() && result["snapshot"] != entry["snapshot"]
            {
                return Err(Error::Integrity("RF 검증 실행 결과가 등록한 설계와 다릅니다."));
            }
            results[phase] = result.clone();
            active |= record["active"] == true;
            rows.push(json!({"case_id":case_id, "phase":phase, "job_id":job.id, "state":record["state"]}));
        }
    }
    if entry["started_at"].is_null() != rows.is_empty()
    {
        return Err(Error::Integrity("RF 검증 시작 기록과 단계의 접수 여부가 다릅니다."));
    }
    Ok((rows, active))
}

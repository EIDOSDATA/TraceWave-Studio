//! @brief 프로젝트 연구의 후보별 실제 격자와 시간 한도를 검토하고 입력 출처를 보존한다.

use super::{InputOwner, Project, Result, StudyPlans, Value, estimated_memory, json};
use crate::project::design_validation::declared_em_diagnostics;
use crate::project::study::adaptive::plan_mesh_hash;
use crate::{Error, canonical_hash};
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

/// @brief 같은 격자점 개수만으로 좌표 일치를 추정하지 않고 원본 세 축의 해시를 비교한다.
fn levels(plans: &[Value], grids: &[f64]) -> Result<(Vec<Value>, usize)>
{
    if plans.is_empty() || plans.len() != grids.len()
    {
        return Err(Error::Integrity("연구의 격자 수준과 실제 계획 수가 일치하지 않습니다."));
    }
    let mut first_level = BTreeMap::new();
    let mut cases = Vec::with_capacity(plans.len());
    for (index, (plan, grid)) in plans.iter().zip(grids).enumerate()
    {
        let resource = &plan["resource_estimate"];
        let lines: [u64; 3] = serde_json::from_value(resource["grid_line_counts"].clone())?;
        let digest = plan_mesh_hash(plan)?;
        let previous = *first_level.entry(digest.clone()).or_insert(index);
        let mut row = json!({
            "grid_mm":grid,"grid_line_counts":lines,"grid_points":lines.into_iter().product::<u64>(),
            "lines_sha256":digest,"cells":resource["cells"],"memory_bytes":estimated_memory(plan)?
        });
        if previous != index
        {
            row["same_mesh_as_level"] = json!(previous + 1);
        }
        cases.push(row);
    }
    Ok((cases, first_level.len()))
}

/// @brief 표시용 진단만 보강하고 승인된 연구 사양과 저장 문서 및 판정 기준은 바꾸지 않는다.
pub(super) fn report(owner: &InputOwner, plans: &StudyPlans, timeout: f64) -> Result<Value>
{
    let (cases, count) = levels(&plans.plans, &plans.spec.grid_levels_mm)?;
    let mut report = json!({
        "revision_id":owner.revision,"condition_id":owner.reference["condition_id"],
        "condition_sha256":owner.reference["condition_sha256"],"specification_sha256":canonical_hash(&owner.specification)?,
        "cases":cases,"distinct_mesh_count":count,"case_timeout_seconds":timeout,
        "first_pass_timeout_seconds":timeout * cases.len() as f64,"preflight_guards":plans.guards,
        "radiation":plans.plans[0]["case"]["projection"]["radiation_recording"]
    });
    match declared_em_diagnostics(&plans.source)
    {
        Ok(issues) => report["design_issues"] = json!(issues),
        Err(error) => report["design_check_error"] = json!(error.to_string()),
    }
    Ok(report)
}

/// @brief 유효한 요청 이력이 있으면 재전송을 먼저 확인하고 새 요청 기간은 현재 저장본에서만 발급한다.
pub(super) fn publication_epoch(project: &mut Project, owner: &InputOwner, now: i64) -> Result<uuid::Uuid>
{
    if let Some(epoch) = project.state.epoch.filter(|epoch| epoch.expires_at > now)
    {
        return Ok(epoch.id);
    }
    if owner.revision != project.saved_revision() || owner.revision != project.head()
    {
        return Err(Error::Conflict("연구를 검토한 개정이 현재 저장 개정과 다릅니다."));
    }
    Ok(project.issue_epoch(now)?.id)
}

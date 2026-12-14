//! @brief 전계 연구의 실제 좌표선과 격자 세분화 근거를 봉인한 후보별로 대조한다.

use super::{BTreeSet, Error, Project, Result, StudyCase, Uuid, Value, json};
use crate::project::field_refinement::mesh_hash;

#[cfg(test)]
mod tests;

/// @brief 자주 읽는 진행 표에는 원문을 읽지 않고 계획 파일의 봉인 해시만 제공한다.
pub(super) fn plan_sha256(case: &StudyCase) -> Result<&str>
{
    case.analysis_plan["artifact"]["sha256"].as_str()
        .filter(|hash| hash.len() == 64 && hash.bytes().all(|digit| digit.is_ascii_hexdigit() && !digit.is_ascii_uppercase()))
        .ok_or(Error::Integrity("전계 후보의 계획 파일에 올바른 SHA-256이 없습니다."))
}

/// @brief 자동 격자의 대표 간격 대신 실제 세 축의 단조 증가 좌표선 수를 곱한다.
fn grid(plan: &Value) -> Result<(u64, String)>
{
    let axes: [Vec<f64>; 3] = serde_json::from_value(plan["case"]["native"]["mesh_mm"].clone())?;
    if axes.iter().any(|axis| axis.len() < 2 || axis.windows(2).any(|pair| pair[0] >= pair[1]))
        || plan["resource_estimate"]["grid_line_counts"] != json!(axes.each_ref().map(Vec::len))
    {
        return Err(Error::Integrity("실제 격자 좌표 순서 또는 축별 선 수가 자원 추정과 다릅니다."));
    }
    let points = axes.iter().map(|axis| axis.len() as u64).product();
    Ok((points, mesh_hash(&axes)?))
}

/// @brief 인접한 두 격자가 직전 실행과 세분화 결정 원문으로 연결되는지 확인한다.
fn check_predecessor(previous: &StudyCase, case: &StudyCase, source_mesh: &Value) -> Result<()>
{
    let lineage = case.refinement.as_ref()
        .ok_or(Error::Integrity("전계 후보가 직전 격자를 세분화한 근거가 없습니다."))?;
    if lineage["previous_result"] != json!(previous.result_id) || lineage["source_mesh_sha256"] != *source_mesh
        || previous.field_decision.as_ref() != lineage.get("decision")
    {
        return Err(Error::Integrity("전계 후보의 원래 격자와 직전 실행 또는 세분화 결정이 다릅니다."));
    }
    Ok(())
}

impl Project
{
    /// @brief 준비 전부터 완료 후까지 등록된 전계 연구의 실제 격자점 수와 메모리 추정치를 검증한다.
    /// @param id 현재 프로젝트의 전계 연구 식별자다.
    /// @return 기준과 후속 후보 순서로 계획 파일 및 격자 해시, 격자점 수, 예상 바이트 수를 반환한다.
    pub fn desktop_field_grid_evidence(&self, id: Uuid) -> Result<Value>
    {
        let study = self.state.studies.get(&id)
            .ok_or(Error::MissingArtifact("현재 프로젝트의 전계 연구를 찾을 수 없습니다."))?;
        if !study.specification["field_adaptive"].is_object()
        {
            return Err(Error::Unsupported("전계 세분화 연구의 격자만 대조할 수 있습니다."));
        }
        if study.id != id || study.cases.first().is_none_or(|case| case.refinement.is_some())
        {
            return Err(Error::Integrity("전계 연구 식별자 또는 첫 기준 격자가 올바르지 않습니다."));
        }
        self.verify_study_definition(study)?;
        let progress = self.desktop_study_progress(id)?;
        let mut plans = BTreeSet::new();
        let mut meshes = BTreeSet::new();
        let mut cases: Vec<Value> = Vec::with_capacity(study.cases.len());
        for (index, case) in study.cases.iter().enumerate()
        {
            let plan = self.verify_study_case(study, case)?;
            let plan_id: Uuid = serde_json::from_value(plan["plan_id"].clone())?;
            let (points, hash) = grid(&plan)?;
            if case.analysis_plan["plan_id"] != json!(plan_id) || !plans.insert(plan_id) || !meshes.insert(hash.clone())
            {
                return Err(Error::Integrity("전계 후보의 계획 식별자가 다르거나 같은 계획 또는 격자가 반복됩니다."));
            }
            if index > 0
            {
                check_predecessor(&study.cases[index - 1], case, &cases[index - 1]["mesh_sha256"])?;
            }
            cases.push(json!({
                "grid_points": points, "estimated_memory_bytes": case.estimated_memory_bytes,
                "plan_sha256": progress["cases"][index]["plan_sha256"], "mesh_sha256": hash
            }));
        }
        Ok(json!({"study_id":id, "cases":cases}))
    }
}

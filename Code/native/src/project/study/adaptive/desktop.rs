//! @brief 완료된 전계 세분화 연구의 선택 영역과 격자 결정, 공통 S11 표본을 읽기 전용으로 대조한다.

use super::{Limits, Project, Study, plan_mesh_hash, region, terminal};
use crate::{Error, Result, canonical_bytes};
use serde_json::{Value, json};
use uuid::Uuid;

mod new_study;

impl Project
{
    /// @brief 저장 당시 판정이 있는 전계 연구에서만 제안 원문과 실제 인접 사례의 관계를 검사한다.
    /// @param id 이미 완료한 연구의 ID다. 현재 편집 조건이나 새 계산은 사용하지 않는다.
    pub fn desktop_adaptive_evidence(&self, id: Uuid) -> Result<Value>
    {
        let study = self.state.studies.get(&id).ok_or(Error::MissingArtifact("저장한 전계 연구가 없습니다."))?;
        self.verify_study_definition(study)?;
        let saved = self.read_study_assessment(study)?
            .ok_or(Error::MissingArtifact("전계 연구의 종료 판정이 게시되지 않았습니다."))?;
        let adaptive = &study.specification["field_adaptive"];
        let limits = Limits::read(&adaptive["limits"])?;
        let decision = &saved["adaptive_mesh_decision"];
        let cases = &study.cases;
        let pairs = saved["comparisons"].as_array()
            .ok_or(Error::Integrity("적응 연구의 인접 비교 기록이 없습니다."))?;
        if cases.is_empty() || cases.len() > limits.max_rounds + 1 || pairs.len() + 1 != cases.len()
            || decision["completed_levels"] != json!(cases.len()) || decision["max_rounds"] != json!(limits.max_rounds)
            || saved["physical_region"] != adaptive["physical_region"]
            || study.specification["port_profile"]["max_s11_complex_delta"] != adaptive["limits"]["max_s11_complex_delta"]
            || cases[0].sample_evidence.is_some()
        {
            return Err(Error::Integrity("저장한 전계 영역 또는 반복 수와 종료 근거가 다릅니다."));
        }
        let mut proposals = Vec::new();
        for (index, case) in cases.iter().enumerate()
        {
            let plan = self.verify_study_case(study, case)?;
            if index > 0
            {
                let published = &pairs[index - 1];
                if case.sample_evidence.as_ref() != Some(published)
                    || published["left"] != json!(index - 1) || published["right"] != json!(index)
                {
                    return Err(Error::Integrity("인접 표본의 등록 내용과 종료 판정이 다릅니다."));
                }
                let original = self.adaptive_sample_comparison(study, index)?;
                let direct = self.field_pair(study, index, &plan)?;
                if original["rows"] != direct["rows"] || original["result_ids"] != direct["result_ids"]
                    || original["max_s11_complex_delta"] != adaptive["limits"]["max_s11_complex_delta"]
                    || original["pair_status"] != direct["pair_status"]
                    || published["passed"] != json!(direct["pair_status"] == "passed")
                    || published["max_s11_complex_delta"] != direct["metrics"]["max_s11_complex_delta"]
                    || published["worst_frequency_hz"] != direct["metrics"]["worst_s11_frequency_hz"]
                    || published["sample_count"] != json!(direct["rows"].as_array().map(Vec::len))
                {
                    return Err(Error::Integrity("봉인한 표본 비교가 두 실제 실행의 복소 S11 원문과 다릅니다."));
                }
            }
            if let Some(reference) = &case.field_decision
            {
                proposals.push(self.checked_proposal(study, index, &plan, reference)?);
            }
            else if index + 1 != cases.len()
            {
                return Err(Error::MissingArtifact("추가 격자의 전계 결정 원문이 없습니다."));
            }
        }
        check_stop(&saved, pairs, &proposals, limits.max_rounds)?;
        Ok(json!({"study_id": id, "decisions": proposals, "assessment": study.assessment}))
    }

    /// @brief 같은 이름의 전계가 있더라도 실행 ID·좌표·격자와 봉인 HDF5가 일치할 때만 수치를 꺼낸다.
    fn checked_proposal(&self, study: &Study, index: usize, plan: &Value, reference: &Value) -> Result<Value>
    {
        let bytes = self.read_artifact_reference(reference, 256 * 1024)?;
        let value: Value = serde_json::from_slice(&bytes)?;
        let run = study.cases[index].result_id.ok_or(Error::MissingArtifact("전계를 생성한 실행이 없습니다."))?;
        let adaptive = &study.specification["field_adaptive"];
        let limits = &adaptive["limits"];
        if canonical_bytes(&value)? != bytes || value["source"]["artifact_id"] != json!(run)
            || value["source"]["kind"] != "solver" || value["source_mesh_sha256"] != plan_mesh_hash(plan)?
        {
            return Err(Error::Integrity("선택한 전계의 실행 또는 실제 격자가 연구 계획과 다릅니다."));
        }
        if value["status"] == "solver_resource_limit"
        {
            check_resource_stop(&value, limits)?;
        }
        else
        {
            let mut selection = self.select_physical_field(run, plan, &adaptive["physical_region"])?;
            selection["stride"] = json!(1);
            let page = self.region_page(run, &selection)?;
            if value["selection"] != selection || page["source_ref"] != value["source_ref"]
                || region::anchor(&page)? != value["physical_selection"]
                || value["revision_id"] != study.snapshot["revision_id"]
                || value["threshold_fraction"] != limits["threshold_fraction"]
                || value["memory_limit_mib"] != limits["memory_limit_mib"]
                || value["added_rules"].as_array().is_none_or(|rules| Some(rules.len() as u64) > limits["max_rules"].as_u64())
                || (index == 0 && adaptive["baseline_reused"] == true && value["source_ref"] != adaptive["seed_field"])
            {
                return Err(Error::Integrity("전계의 봉인 원문, 단면 또는 세분화 한도가 다릅니다."));
            }
        }
        if let Some(next) = study.cases.get(index + 1)
        {
            let lineage = next.refinement.as_ref().ok_or(Error::MissingArtifact("다음 격자의 선택 이력이 없습니다."))?;
            if value["status"] != "refined" || lineage["decision"] != *reference
                || value["predicted_bytes"] != json!(next.estimated_memory_bytes)
                || lineage["rules_added"] != json!(value["added_rules"].as_array().map(Vec::len))
            {
                return Err(Error::Integrity("제안의 원문이나 예상 메모리가 추가 격자의 계획과 다릅니다."));
            }
        }
        Ok(json!({
            "level": index + 1, "run": run, "status": value["status"], "field": value["source_ref"],
            "source_points": value["source_grid_points"], "next_points": value["next_grid_points"],
            "eligible": value["eligible_intervals"], "rules": value["added_rules"].as_array().map(Vec::len),
            "predicted_bytes": value["predicted_bytes"], "proof": reference["sha256"],
        }))
    }
}

/// @brief 자원 제한으로 실제 제안이 생성되지 않았을 때에는 원래 한도만 인정한다.
pub(super) fn check_resource_stop(value: &Value, limits: &Value) -> Result<()>
{
    if value["limits"] != *limits || !value["physical_selection"].is_null()
        || ["source_ref", "selection", "source_grid_points", "eligible_intervals", "added_rules",
            "next_grid_points", "predicted_bytes"].iter().any(|key| value.get(*key).is_some())
    {
        return Err(Error::Integrity("자원 제한으로 중지한 연구의 당시 한도 또는 제안 기록이 다릅니다."));
    }
    Ok(())
}

/// @brief 최초 기준 충족이나 반복 상한 직후에는 새 제안 없이 끝나야 한다.
pub(super) fn check_stop(saved: &Value, pairs: &[Value], proposals: &[Value], rounds: usize) -> Result<()>
{
    let first_pass = pairs.iter().position(|row| row["passed"] == true);
    let count = pairs.len();
    let reason = if let Some(index) = first_pass
    {
        if index + 1 != count || proposals.len() != count
        {
            return Err(Error::Integrity("복소 S11 기준 충족 뒤에 추가 격자나 결정이 있습니다."));
        }
        "stability_reached"
    }
    else if count == rounds && proposals.len() == count
    {
        "round_limit"
    }
    else if count < rounds && proposals.len() == count + 1
    {
        terminal(&proposals[count]["status"])?
    }
    else
    {
        return Err(Error::Integrity("마지막 격자의 결정과 반복 한도가 서로 다릅니다."));
    };
    let port = if first_pass.is_some()
    {
        "passed"
    }
    else
    {
        "not_established"
    };
    if saved["adaptive_mesh_decision"]["reason"] != reason || saved["port_stability"] != port
        || saved["radiation_mesh_stability"] != "not_evaluated"
    {
        return Err(Error::Integrity("전계 연구의 종료 사유가 실제 비교 및 포트·방사 판정과 다릅니다."));
    }
    Ok(())
}

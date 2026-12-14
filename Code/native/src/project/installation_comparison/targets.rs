//! @brief 계산 시점의 설계 목표와 같은 실행을 등록한 뒤 저장한 평가의 목표를 분리한다.

use super::{Error, InstallationComparison, Project, Result, Value};
use crate::canonical::canonical_hash;
use crate::project::{NETWORK_LIBRARY, network_import};
use serde_json::json;

mod assessments;

#[cfg(test)]
mod tests;

impl Project
{
    /// @brief 비교에 고정한 한쪽 실행의 목표 원문과 연결된 판정만 읽는다.
    /// @param report 설치 비교를 열 때 고정한 실행과 입력이다.
    /// @param side 기준 실행은 0, 비교 실행은 1이다.
    /// @return 계산 스냅샷의 목표와 후속 평가의 목표를 별개 목록으로 반환한다.
    pub fn installation_targets(&self, report: &InstallationComparison, side: usize) -> Result<Value>
    {
        let input = report.inputs.get(side).ok_or(Error::Schema("기준 또는 비교 실행을 선택하세요."))?;
        let source = &input["source"];
        let pin = &input["pin"];
        let observation = &report.observations[side];
        if source["kind"] != "solver" || observation["source"] != *source || observation["pin"] != *pin
            || self.installation_inputs(source, pin)? != *input
        {
            return Err(Error::Integrity("설치 비교의 입력과 관측이 같은 해석 실행을 가리키지 않습니다."));
        }
        let selected = self.pinned_source(source, pin)?;
        let id = serde_json::from_value(source["artifact_id"].clone())?;
        let job = self.completed_solver_job(id)?;
        let operation = job.events.last().and_then(|event| event.get("operation_result"))
            .ok_or(Error::Integrity("완료한 해석의 게시 결과가 없습니다."))?;
        let current = self.read_revision(self.head())?;
        let targets = selected.document["targets"].as_array().into_iter().flatten()
            .map(|target| target_record(target, &current)).collect::<Result<Vec<_>>>()?;
        let library = &current["extensions"][NETWORK_LIBRARY];
        let mut assessments = Vec::new();
        for entry in library["datasets"].as_array().into_iter().flatten()
        {
            if !network_import::is_native_projection(entry)
                || !library["assessments"].as_array().into_iter().flatten().any(|item| item["dataset_id"] == entry["id"])
            {
                continue;
            }
            let anchor = json!({"kind":"network","dataset_id":entry["id"],"revision_id":self.head(),"snapshot_id":null});
            let detail = self.describe_result(&anchor)?;
            let projection = self.pinned_source(&anchor, &detail["pin"])?;
            if !matches_run(&projection.dataset["provenance"], &source["artifact_id"], operation)?
            {
                continue;
            }
            for record in &projection.assessments
            {
                assessments.push(self.installation_assessment(&anchor, &detail["pin"], record, &current)?);
            }
        }
        Ok(json!({"targets":targets, "assessments":assessments}))
    }
}

/// @brief 같은 설계에서 계산했더라도 실행 ID, 스냅샷과 원래 회로망 파일이 모두 일치해야 한다.
fn matches_run(provenance: &Value, run: &Value, operation: &Value) -> Result<bool>
{
    let projection = &provenance["native_solver_projection"];
    if projection["artifact_id"] != *run
    {
        return Ok(false);
    }
    if provenance["run_id"] != *run || !operation["snapshot"].is_object() || !operation["normalized_result"].is_object()
        || provenance["snapshot"] != operation["snapshot"] || projection["original_result"] != operation["normalized_result"]
    {
        return Err(Error::Integrity("등록한 해석의 스냅샷 또는 원래 복소 자료가 선택한 실행과 다릅니다."));
    }
    Ok(true)
}

/// @brief 현재 설계에서 동일한 목표 ID의 개정만 비교하며 과거 목표의 본문을 바꾸지 않는다.
fn target_record(target: &Value, current: &Value) -> Result<Value>
{
    if !target["id"].is_string() || !target["revision_id"].is_string()
    {
        return Err(Error::Integrity("보존한 설계 목표의 식별자와 개정을 확인할 수 없습니다."));
    }
    let revision = current["targets"].as_array().into_iter().flatten()
        .find(|item| item["id"] == target["id"]).map(|item| &item["revision_id"]);
    Ok(json!({
        "id":target["id"], "name":target["name"], "target_revision_id":target["revision_id"],
        "current_target_revision":revision, "target_changed":revision != Some(&target["revision_id"]),
        "sha256":canonical_hash(target)?, "target_original":target
    }))
}

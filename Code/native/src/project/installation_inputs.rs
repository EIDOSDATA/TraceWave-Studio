//! @brief 두 설치 사례의 비교에 쓰는 기판과 실제 해석 입력을 봉인한 실행에서 읽는다.

use super::Project;
use crate::{Error, Result, solver::NATIVE_PCB_PROFILE};
use serde_json::{Value, json};

mod physical;
#[cfg(test)]
mod tests;

impl Project
{
    /// @brief 등록한 복소 표나 고정 참조 사례에 현재 기판의 조건을 붙이지 않는다.
    pub(super) fn installation_inputs(&self, source: &Value, pin: &Value) -> Result<Value>
    {
        let selected = self.pinned_source(source, pin)?;
        if source["kind"] != "solver"
        {
            return Err(Error::Unsupported("설치 조건을 비교할 완료 해석을 선택하세요."));
        }
        let run = serde_json::from_value(source["artifact_id"].clone())?;
        let job = self.completed_solver_job(run)?;
        let operation = job.events.last().and_then(|event| event.get("operation_result"))
            .ok_or(Error::Integrity("완료 해석의 게시 기록이 없습니다."))?;
        if operation["profile"] != NATIVE_PCB_PROFILE
        {
            return Err(Error::Unsupported("사용자 기판을 계산한 완료 해석에서 설치 조건을 확인하세요."));
        }
        let manifest: Value = serde_json::from_slice(&self.read_solver_manifest(job)?)?;
        let provenance = &manifest["provenance"];
        let snapshot = &operation["snapshot"];
        if provenance["input_scope"] != "saved_pcb" || provenance["run_id"] != source["artifact_id"]
            || provenance["revision_id"] != selected.document["revision_id"]
            || provenance["project_id"] != selected.document["project_id"]
            || provenance["source_hash"] != snapshot["content_hash"]
        {
            return Err(Error::Integrity("선택한 기판과 계산 당시의 원본이 다릅니다."));
        }
        let (bytes, reference) = self.read_solver_raw(job, &manifest, "case.json")?;
        if reference["sha256"] != provenance["case_sha256"]
        {
            return Err(Error::Integrity("해석에 사용한 입력의 지문이 다릅니다."));
        }
        let case: Value = serde_json::from_slice(&bytes)?;
        let document = &selected.document;
        Ok(json!({
            "source":source, "pin":pin, "revision_id":document["revision_id"],
            "board":row(physical::board(document, &case), "기판 치수·적층 또는 해석 형상 미기록"),
            "ports":row(physical::ports(&case), "급전 위치·저항 또는 기준면 미기록"),
            "materials":row(physical::materials(&case), "계산에 사용한 재료 물성 미기록"),
            "environment":row(physical::environment(document), "외부 설치물의 계산 반영 여부 미확인")
        }))
    }
}

/// @brief 항목별 미기록을 두 값이 같은 것으로 판정하지 않도록 비교값과 설명을 분리한다.
fn row(reading: Option<(Value, String)>, missing: &str) -> Value
{
    match reading
    {
        Some((value, display)) => json!({"value":value, "display":display}),
        None => json!({"value":null, "display":missing}),
    }
}

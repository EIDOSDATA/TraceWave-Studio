//! @brief 고정된 결과의 조회 개정과 계산 입력을 분리해 선택한 자료의 분석 범위를 설명한다.

use super::{NetworkPage, Project, Result, Value, bounded_result, json};
use crate::project::network_import::is_native_projection;

#[cfg(test)]
mod tests;

impl Project
{
    /// @brief 확인한 원본의 급전·기준면과 실행 근거를 돌려준다.
    /// @details 등록 자료는 원래 입력 개정을 유지하되 별도 실행의 방사·필드 자료를 가져오지 않는다.
    pub fn desktop_analysis_conditions(&self, source: &Value, pin: &Value) -> Result<Value>
    {
        let selected = self.pinned_source(source, pin)?;
        let producer = selected.producer(source)?;
        let projected = selected.document_role == "library_anchor"
            && is_native_projection(&selected.record["entry"]);
        let dataset = &selected.dataset;
        let original = if projected
        {
            &dataset["provenance"]["snapshot"]
        }
        else if selected.document_role == "calculation_snapshot"
        {
            &selected.snapshot
        }
        else
        {
            &Value::Null
        };
        let run = if projected
        {
            dataset["provenance"]["run_id"].clone()
        }
        else
        {
            json!(producer)
        };
        let (fields, radiation) = producer.map(|id| self.solver_recordings(id)).transpose()?.unwrap_or_default();
        let input = &original["revision_id"];
        let current = self.head();
        let table = NetworkPage::decode(dataset)?;
        let descriptor = table.descriptor(dataset);
        bounded_result(json!({
            "source":source, "pin":pin, "source_document_role":selected.document_role,
            "lookup_revision":selected.document["revision_id"], "current_revision":current,
            "input_revision":input, "input_snapshot":original["snapshot_id"], "run_id":run,
            "input_matches_current":input.as_str().map(|value| value == current.to_string()),
            "parameter_kind":descriptor["parameter_kind"], "sample_count":descriptor["sample_count"],
            "invalid_value_count":descriptor["invalid_value_count"],
            "port_ids":descriptor["port_ids"], "reference_planes":descriptor["reference_planes"],
            "z0_ohm":descriptor["z0_ohm"], "z0_frequency_dependent":descriptor["z0_frequency_dependent"],
            "views":{"network":true, "smith":table.is_s(), "radiation":radiation, "field":fields},
            "states":selected.states()
        }))
    }
}

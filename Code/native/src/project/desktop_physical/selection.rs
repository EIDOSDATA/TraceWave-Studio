//! @brief 설치 환경을 활성화하지 않고 물체와 해석 제외 범위를 비교한다.

use super::*;

impl Project
{
    /// @brief 실제 활성 환경을 바꾸지 않고 선택한 환경의 외부 물체와 해석 제외 이유를 조회한다.
    /// @param selected 기준 PCB만 확인할 때는 None을 지정한다.
    pub fn desktop_scenario_selection(&self, expected: Uuid, selected: Option<Uuid>) -> Result<Value>
    {
        if self.head() != expected
        {
            return Err(Error::Conflict("현재 개정에서 설치 시나리오를 다시 선택하십시오."));
        }
        let document = self.read_revision(expected)?;
        let mut setup = physical_setup::model(&document)?;
        let active = setup["active_scenario_id"].clone();
        let chosen = physical_setup::record(&setup, Section::Scenario, selected)?;
        setup["active_scenario_id"] = json!(selected);
        let parts = setup["parts"].as_array().into_iter().flatten()
            .filter(|item| selected.is_some() && item["scenario_id"] == setup["active_scenario_id"])
            .map(|item|
            {
                json!({
                    "id": item["id"], "name": item["name"], "kind": item["kind"],
                    "visible": item["visible"], "include_in_export": item["include_in_export"],
                    "include_in_em": item["include_in_em"],
                })
            }).collect::<Vec<_>>();
        Ok(json!({
            "revision_id": expected, "active_scenario_id": active, "selected_scenario_id": selected,
            "selected_name": chosen["name"], "source_refs": chosen["source_refs"],
            "parts": parts, "em_status": physical_setup::em_exclusions(&setup)?,
        }))
    }
}

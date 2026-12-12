//! @brief 저장된 결합의 원래 부하·회로·기준면과 복소 표본에 연결된 전력 진단을 대조한다.

use super::{NetworkPage, Project, ResultSource, canonical_hash};
use crate::{Error, Result};
use serde_json::Value;

mod power;
#[cfg(test)]
mod tests;

/// @brief 동일 개정의 등록 항목 한 개만 선택해 다른 부하나 회로로 대체하지 않는다.
fn registered<'a>(entries: &'a Value, id: &Value) -> Result<&'a Value>
{
    let mut matching = entries.as_array().into_iter().flatten().filter(|row| row["id"] == *id);
    let first = matching.next().ok_or(Error::Integrity("저장한 결합 부하 또는 회로가 같은 개정에 없습니다."))?;
    if !id.is_string() || matching.next().is_some()
    {
        return Err(Error::Integrity("저장한 결합 입력의 식별자가 없거나 중복됩니다."));
    }
    Ok(first)
}

/// @brief 선택한 결과의 고정 개정에서 부하를 읽고 원래 계산에 기록된 조건만 반환한다.
pub(super) fn conditions(project: &Project, result: &ResultSource) -> Result<Value>
{
    let entry = &result.record["entry"];
    let Some([load_id]) = entry["inputs"].as_array().map(Vec::as_slice) else
    {
        return Err(Error::Integrity("외부 정합망 결과에 원래 부하 하나가 필요합니다."));
    };
    let library = &result.document["extensions"][crate::project::NETWORK_LIBRARY];
    let load = registered(&library["datasets"], load_id)?;
    let circuit = registered(&library["circuits"], &entry["circuit_id"])?;
    let source = project.read_network_source(load)?;
    let dataset = &result.dataset;
    NetworkPage::decode(&source)?;
    NetworkPage::decode(dataset)?;
    let conditions = &dataset["provenance"]["matching_conditions"];
    let definition = &circuit["definition"];
    let last = dataset["provenance"]["network_operations"].as_array().and_then(|rows| rows.last())
        .ok_or(Error::Integrity("저장된 정합망의 결합 연산이 없습니다."))?;
    if !matches!(source["parameter_kind"].as_str(), Some("S" | "Z")) || dataset["parameter_kind"] != "S"
        || source["port_ids"].as_array().is_none_or(|ports| ports.len() != 1)
        || conditions["source_hash"] != canonical_hash(&source)? || conditions["source_kind"] != source["parameter_kind"]
        || conditions["load_reference_plane"] != source["reference_planes"][0]
        || conditions["load_reference_plane"] != definition["load_reference_plane"]
        || conditions["input_reference_plane"] != definition["input_reference_plane"]
        || conditions["input_reference_plane"] != dataset["reference_planes"][0]
        || !conditions["input_reference_plane"].is_string()
        || conditions["power_basis"] != "unit_incident_power_at_each_input" || conditions["loss_model"] != "ideal_rlc_only"
        || last["options"]["operation"] != "ideal_rlc" || last["options"]["definition"] != *definition
        || last["options"]["definition_hash"] != canonical_hash(definition)?
        || ["frequency_hz", "port_ids", "z0_ohm"].iter().any(|field| dataset[*field] != source[*field])
    {
        return Err(Error::Integrity("저장된 정합망의 복소 부하, 회로 정의 또는 기준면이 결합 기록과 다릅니다."));
    }
    Ok(conditions.clone())
}

/// @brief 선택 페이지에서 결합 순번·상태와 전력 진단을 연결하며 미기록 표본은 평가하지 않는다.
pub(super) fn check_page(dataset: &Value, page: &Value) -> Result<()>
{
    let frequencies = dataset["frequency_hz"].as_array().ok_or(Error::Integrity("결합 결과의 주파수 축이 없습니다."))?;
    let offset = page["offset"].as_u64().and_then(|n| usize::try_from(n).ok())
        .ok_or(Error::Integrity("결합 진단의 시작 순번이 없습니다."))?;
    let diagnostics = page["diagnostics"].as_array().ok_or(Error::Integrity("결합 진단의 표본이 없습니다."))?;
    if page["total"] != frequencies.len() || offset > frequencies.len() || diagnostics.len() > frequencies.len() - offset
    {
        return Err(Error::Integrity("결합 진단과 저장된 복소 표본의 개수가 다릅니다."));
    }
    for (step, row) in diagnostics.iter().enumerate()
    {
        let index = offset + step;
        if row["frequency_hz"].as_f64() != frequencies[index].as_f64()
            || row["status"] != dataset["sample_status"][index][0][0]
            || !power::matches(&dataset["values_ri"][index][0][0], row)
        {
            return Err(Error::Integrity("결합 진단의 주파수, 상태 또는 전력 수지가 복소 표본과 다릅니다."));
        }
    }
    Ok(())
}

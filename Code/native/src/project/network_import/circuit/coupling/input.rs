//! @brief 결합 전 고정 입력의 등록 원문과 전 표본을 검사한다. 회로 계산 또는 저장 요청을 만들지 않는다.

use super::{Error, NetworkPage, Project, Result, Value, canonical_hash, json, real_references, require_basis};

#[cfg(test)]
mod tests;

/// @brief 1포트 조건·파 규약·시간 부호를 실제 회로 계산과 같은 순서로 판독한다.
pub(super) fn load_sign(data: &Value) -> Result<f64>
{
    if data["port_ids"].as_array().is_none_or(|ports| ports.len() != 1)
        || !matches!(data["parameter_kind"].as_str(), Some("S" | "Z"))
    {
        return Err(Error::Unsupported("외부 RLC는 1포트 복소 S 또는 Z 부하를 지원합니다."));
    }
    require_basis(data)?;
    match data["phasor_convention"].as_str()
    {
        Some("exp(+j*omega*t)") => Ok(1.0),
        Some("exp(-j*omega*t)") => Ok(-1.0),
        _ => Err(Error::Unsupported("RLC 결합에는 시간/위상 부호 규약이 필요합니다.")),
    }
}

/// @brief 전체 축과 표시 채널의 원래 마스크를 대조한다. 미기록과 수치 실패를 따로 센다.
fn report(data: &Value) -> Result<Value>
{
    NetworkPage::decode(data)?;
    let axis = data["frequency_hz"].as_array().ok_or(Error::Integrity("주파수 축이 없습니다."))?;
    let mut valid = 0;
    let mut missing = 0;
    let mut bad_reference = None;
    for index in 0..axis.len()
    {
        if data["valid_mask"][index][0][0] == true
        {
            valid += 1;
        }
        else if data["sample_status"][index][0][0] == "missing"
        {
            missing += 1;
        }
        if bad_reference.is_none() && real_references(&data["z0_ohm"][index]).is_err()
        {
            bad_reference = Some(index + 1);
        }
    }
    let issue = load_sign(data).err().map(|error| error.to_string());
    Ok(json!({
        "count":axis.len(), "valid":valid, "missing":missing, "other_invalid":axis.len() - valid - missing,
        "first_bad_reference":bad_reference, "basis_issue":issue
    }))
}

impl Project
{
    /// @brief 선택한 고정 개정과 파일들이 모두 일치할 때만 화면용 진단을 돌려준다.
    pub fn inspect_desktop_matching_input(&self, source: &Value, pin: &Value) -> Result<Value>
    {
        if source["revision_id"] != json!(self.head())
        {
            return Err(Error::Conflict("현재 개정에서 고정 부하를 다시 선택하십시오."));
        }
        let entry = self.pinned_network_record(source, pin)?;
        let data = self.read_fixed_load(&entry)?;
        if entry["id"] != source["dataset_id"] || pin["dataset_sha256"] != canonical_hash(&data)?
        {
            return Err(Error::Integrity("고정 부하의 등록 ID 또는 정규 내용 해시가 다릅니다."));
        }
        let mut result = report(&data)?;
        result["raw_verified"] = json!(entry["kind"] == "imported");
        result["hdf5_verified"] = json!(!entry["normalized_hdf5"].is_null());
        Ok(result)
    }
}

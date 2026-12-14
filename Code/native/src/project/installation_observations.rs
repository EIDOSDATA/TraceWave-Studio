//! @brief 설치 비교에서 원거리장과 첫 급전의 직접 기록을 동일한 실행과 주파수에 고정한다.

use super::{Project, network_page::NetworkPage, result_metrics, solver_view::RadiationEvidence};
use crate::{Error, Result};
use serde_json::{Value, json};

#[cfg(test)]
mod tests;

impl Project
{
    /// @brief 기록한 방사 주파수에서만 전력·효율과 원래의 복소 S11을 함께 반환한다.
    /// @param source 비교 목록에 고정된 결과 식별자다.
    /// @param pin 해당 실행과 복소 회로망 자료를 봉인한 해시다.
    /// @return 방사 기록이 없으면 빈 행과 사유를, 선언한 원문이 손상됐으면 오류를 반환한다.
    pub(super) fn installation_observations(&self, source: &Value, pin: &Value) -> Result<Value>
    {
        let result = self.pinned_source(source, pin)?;
        let evidence = match result.producer(source)?
        {
            Some(run) if self.solver_recordings(run)?.1 => Some(self.solver_radiation_evidence(run)?),
            _ => None,
        };
        observation_view(source, pin, result.states(), &result.dataset, evidence)
    }
}

/// @brief 방사 기록의 중심과 각도 축을 보존하고 전력 화면과 같은 분모와 단위를 적용한다.
fn observation_view(
    source: &Value, pin: &Value, states: Value, dataset: &Value, evidence: Option<RadiationEvidence>,
) -> Result<Value>
{
    let table = NetworkPage::decode(dataset)?;
    let mut view = json!({
        "center_m":null, "radius_m":null, "frequency_hz":[], "theta_deg":[], "phi_deg":[]
    });
    let radiation = if let Some(evidence) = evidence
    {
        let observations = evidence.observations;
        let center = &evidence.recording["center_m"];
        if !center.as_array().is_some_and(|values|
            values.len() == 3 && values.iter().all(|value| value.as_f64().is_some_and(f64::is_finite)))
        {
            return Err(Error::Integrity("방사 기록의 중심 좌표 세 개를 확인할 수 없습니다."));
        }
        view["center_m"] = center.clone();
        view["radius_m"] = json!(observations.radius_m);
        view["theta_deg"] = json!(observations.theta_deg);
        view["phi_deg"] = json!(observations.phi_deg);
        view["frequency_hz"] = json!(observations.frames.iter().map(|frame| frame.frequency_hz).collect::<Vec<_>>());
        Some((observations, evidence.reference))
    }
    else
    {
        None
    };
    let mut metrics = result_metrics::view(source, pin, states, &dataset["conditions"]["reference_scope"], radiation)?;
    let rows = metrics["rows"].as_array_mut().ok_or(Error::Integrity("방사 전력 표본 목록이 없습니다."))?;
    for row in rows
    {
        attach_s11(row, &table)?;
    }
    for key in ["source", "pin", "states", "status", "warnings", "rows", "source_refs", "power_unit",
        "absolute_power_w", "interpolation", "physics_validated", "reference_scope"]
    {
        view[key] = metrics[key].take();
    }
    Ok(view)
}

/// @brief 원래 S11이 없는 경우에도 같은 주파수에서 관측한 방사 전력은 남긴다.
fn attach_s11(row: &mut Value, table: &NetworkPage) -> Result<()>
{
    let frequency = row["frequency_hz"].as_f64().ok_or(Error::Integrity("방사 전력의 주파수가 없습니다."))?;
    row["s11"] = Value::Null;
    if !table.is_s()
    {
        row["s11_reason"] = json!("복소 S 회로망 자료가 없습니다.");
        return Ok(());
    }
    let point = table.marker([0, 0], frequency)?["point"].take();
    if point.is_null()
    {
        row["s11_reason"] = json!("같은 주파수의 S11 기록이 없습니다.");
    }
    else if point["origin"] != "computed"
    {
        row["s11_reason"] = json!("같은 실행의 직접 계산 표본이 아닙니다.");
    }
    else
    {
        row["s11_reason"] = json!((point["valid"] != true).then_some("같은 주파수의 S11 표본이 유효하지 않습니다."));
        row["s11"] = point;
    }
    Ok(())
}

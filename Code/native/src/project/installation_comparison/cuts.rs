//! @brief 두 설치 사례의 같은 기록 주파수에서 봉인된 방사 패턴을 다시 읽는다.

use super::{Error, InstallationComparison, Project, Result, common_rows, coordinates};
use crate::project::result_radiation::{self, RadiationObservable, RadiationPattern};
use serde_json::json;

#[cfg(test)]
mod tests;

impl Project
{
    /// @brief 두 실행의 입력과 원거리장 지문을 재검사하고 기록 각도별 원래 dBi를 반환한다.
    /// @param report 설치 비교에서 고정한 실행과 관측 행이다.
    /// @param index 두 원본의 공통 주파수 목록에서 선택한 위치다.
    /// @param quantity 지향성, 이득, 실현 이득 중 하나다.
    /// @return 비교 순서의 두 격자다. 좌표나 주파수가 다르면 보간 없이 거부한다.
    pub fn installation_patterns(&self, report: &InstallationComparison, index: usize,
        quantity: RadiationObservable) -> Result<[RadiationPattern; 2]>
    {
        let metric = match quantity
        {
            RadiationObservable::Directivity => "directivity_dbi",
            RadiationObservable::Gain => "gain_dbi",
            RadiationObservable::RealizedGain => "realized_gain_dbi",
            _ => return Err(Error::Unsupported("지향성, 이득 또는 실현 이득을 선택하세요.")),
        };
        let [left, right] = selected_rows(report, index)?;
        let read = |side: usize, frequency: usize| -> Result<RadiationPattern>
        {
            let input = &report.inputs[side];
            let view = &report.observations[side];
            let source = &input["source"];
            let pin = &input["pin"];
            if source["kind"] != "solver" || view["source"] != *source || view["pin"] != *pin
                || self.installation_inputs(source, pin)? != *input
            {
                return Err(Error::Integrity("설치 비교를 시작한 실행의 입력과 지문이 다릅니다."));
            }
            let id = serde_json::from_value(source["artifact_id"].clone())?;
            let evidence = self.solver_radiation_evidence(id)?;
            let data = evidence.observations;
            let frame = data.frames.get(frequency).ok_or(Error::Integrity("선택한 방사 기록이 없습니다."))?;
            let axes = json!({"center_m":evidence.recording["center_m"], "radius_m":data.radius_m,
                "theta_deg":data.theta_deg, "phi_deg":data.phi_deg});
            let row = &view["rows"][frequency];
            if coordinates(view, &axes) != Some(true) || view["source_refs"] != json!([evidence.reference])
                || row["source_refs"] != view["source_refs"] || row[metric] != frame.metrics[metric]
                || row["frequency_hz"].as_f64() != Some(frame.frequency_hz)
                || view["frequency_hz"][frequency].as_f64() != Some(frame.frequency_hz)
            {
                return Err(Error::Integrity("선택한 관측 행의 지문, 좌표, 주파수 또는 최댓값이 원본과 다릅니다."));
            }
            result_radiation::from_observations(data, frequency, quantity)
        };
        Ok([read(0, left)?, read(1, right)?])
    }
}

/// @brief 화면에 보관한 일치 판정과 행 번호를 현재 관측 표에서 다시 확인한다.
fn selected_rows(report: &InstallationComparison, index: usize) -> Result<[usize; 2]>
{
    let [a, b] = &report.observations;
    if report.same_coordinates != Some(true) || coordinates(a, b) != Some(true)
    {
        return Err(Error::Unsupported("원점, 반경과 기록 각도가 같은 방사 자료가 필요합니다."));
    }
    if common_rows(a, b)? != report.common
    {
        return Err(Error::Integrity("비교할 주파수와 관측 행의 연결이 달라졌습니다."));
    }
    report.common.get(index).copied().ok_or(Error::Resource("두 실행에 공통으로 기록된 주파수를 선택하세요."))
}

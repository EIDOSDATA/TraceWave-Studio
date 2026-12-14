//! @brief 설치 비교의 두 원본에서 선택한 주파수의 실제 필드 성분을 읽는다.

use super::{Error, InstallationComparison, Project, Result, Value};
use crate::FieldQuery;
use serde_json::json;

#[cfg(test)]
mod tests;

impl Project
{
    /// @brief 설치 입력과 관측 기록이 원래 두 실행에 속하는지 확인한 뒤 필드 원문을 검증한다.
    /// @param report 비교에 고정한 입력과 관측 쌍이다.
    /// @return 미기록 상태는 그대로 반환하고 선언된 원시 파일이 손상된 경우 두 실행 모두 표시하지 않는다.
    pub fn installation_fields(&self, report: &InstallationComparison) -> Result<[Value; 2]>
    {
        let original = self.compare_installation(&report.inputs)?;
        if original.inputs != report.inputs || original.observations != report.observations
            || original.common != report.common
        {
            return Err(Error::Integrity("설치 비교의 입력이나 주파수 기록이 고정한 두 실행과 다릅니다."));
        }
        let read = |input: &Value|
        {
            self.read_pinned_fields(&input["source"], &input["pin"], FieldQuery::Describe)
        };
        Ok([read(&report.inputs[0])?, read(&report.inputs[1])?])
    }

    /// @brief 성분마다 다른 실제 격자의 가운데 한 점을 원래 복소 단면 응답으로 반환한다.
    /// @param report 설치 비교에서 고정한 두 실행이다.
    /// @param side 기준은 0, 비교는 1이다.
    /// @param frequency_hz 두 실행의 방사 또는 내부 필드에 공통으로 기록된 주파수다.
    /// @param label 원문에 기록한 Ex, Ey, Ez, Hx, Hy, Hz 중 하나다.
    /// @return 축별 표본 수의 절반을 내림한 인덱스에서 읽은 1행 1열의 원문이다.
    pub fn installation_field_sample(&self, report: &InstallationComparison, side: usize,
        frequency_hz: f64, label: &str) -> Result<Value>
    {
        if side >= report.inputs.len() || !frequency_hz.is_finite() || frequency_hz <= 0.
            || !matches!(label, "Ex" | "Ey" | "Ez" | "Hx" | "Hy" | "Hz")
        {
            return Err(Error::Schema("실행, 주파수와 필드 성분을 확인하세요."));
        }
        let fields = self.installation_fields(report)?;
        let radiation = report.common.iter().any(|indices|
        {
            report.observations[0]["rows"][indices[0]]["frequency_hz"].as_f64() == Some(frequency_hz)
        });
        if !radiation && !fields.iter().all(|view| monitors(view, frequency_hz).next().is_some())
        {
            return Err(Error::Unsupported("두 실행의 공통 방사 또는 필드 주파수를 선택하세요."));
        }
        let (monitor, component) = monitors(&fields[side], frequency_hz).find_map(|monitor|
        {
            let item = monitor["components"].as_array()?.iter().find(|item| item["label"] == label)?;
            Some((monitor, item))
        }).ok_or(Error::MissingArtifact("선택한 실행과 주파수에 해당 필드 성분이 없습니다."))?;
        let [x, y, z] = center(component)?;
        let selection = json!({
            "monitor_id":monitor["monitor_id"], "component":component["component"], "frequency_index":0,
            "plane":{"normal_axis":"z", "index":z}, "stride":1,
            "roi":{"u_start":x, "v_start":y, "u_count":1, "v_count":1}
        });
        let input = &report.inputs[side];
        let page = self.read_pinned_fields(&input["source"], &input["pin"], FieldQuery::Page(&selection))?;
        let axes = &component["coordinates_mm"];
        if page["selection"] != selection || page["source_ref"] != monitor["source_ref"]
            || page["frequency_hz"].as_f64() != Some(frequency_hz) || page["unit"] != monitor["unit"]
            || page["u_axis"] != "x" || page["v_axis"] != "y"
            || page["u_coordinates_mm"][0] != axes["x"][x] || page["v_coordinates_mm"][0] != axes["y"][y]
            || page["normal_position_mm"] != axes["z"][z]
        {
            return Err(Error::Integrity("필드 원문의 주파수, 좌표 또는 지문이 선택한 성분과 다릅니다."));
        }
        Ok(page)
    }
}

/// @brief 원본 한 파일은 주파수 하나에 해당한다. 다른 주파수의 성분은 대신 표시하지 않는다.
fn monitors(view: &Value, hz: f64) -> impl Iterator<Item = &Value>
{
    view["monitors"].as_array().into_iter().flatten().filter(move |monitor|
    {
        monitor["frequency_hz"].as_array().is_some_and(|values|
        {
            values.len() == 1 && values[0].as_f64() == Some(hz)
        })
    })
}

/// @brief 성분의 Yee 좌표를 축별로 읽는다. 짝수 표본의 중간 두 값을 평균하지 않는다.
fn center(component: &Value) -> Result<[usize; 3]>
{
    let index = |axis: &str| -> Result<usize>
    {
        component["coordinates_mm"][axis].as_array().filter(|values| !values.is_empty())
            .map(|values| values.len() / 2).ok_or(Error::Integrity("필드 성분의 기록 좌표가 없습니다."))
    };
    Ok([index("x")?, index("y")?, index("z")?])
}

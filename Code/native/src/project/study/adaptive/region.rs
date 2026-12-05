//! @brief 연구의 원래 물리 단면과 영역을 다음 실제 Yee 표본에 연결한다.

use super::*;
use crate::project::FieldQuery;

const AXES: [&str;3] = ["x","y","z"];

impl Project
{
    pub(super) fn region_page(&self, id: Uuid, selection: &Value) -> Result<Value>
    {
        if !matches!(selection["monitor_id"].as_str(),Some("probe_electric" | "electric"))
        {
            return Err(Error::Unsupported("전기장 모니터를 선택하십시오."));
        }
        let mut request = selection.clone();
        request["stride"] = json!(1);
        self.solver_fields(id,FieldQuery::Page(&request))
    }

    /// @brief 원래 기록 주파수와 영역에 해당하는 실제 다음 표본의 범위를 고른다.
    pub(super) fn select_physical_field(&self, id: Uuid, plan: &Value, region: &Value) -> Result<Value>
    {
        let describe = self.solver_fields(id,FieldQuery::Describe)?;
        let monitor = describe["monitors"].as_array().into_iter().flatten().find(|row| row["monitor_id"] == region["monitor_id"])
            .ok_or(Error::MissingArtifact("다음 사례에 원래 전기장을 기록하지 않았습니다."))?;
        let component = &region["component"];
        let model = monitor["components"].as_array().into_iter().flatten().find(|row| row["component"] == *component)
            .ok_or(Error::Integrity("다음 사례의 원래 전기장 성분을 찾지 못했습니다."))?;
        let normal = region["normal_axis"].as_str().ok_or(Error::Schema("원래 전계의 단면 축이 없습니다."))?;
        let plane = region["plane_mm"].as_f64().ok_or(Error::Integrity("연구의 봉인 단면 위치가 없습니다."))?;
        let frequencies = monitor["frequency_hz"].as_array().ok_or(Error::Integrity("다음 전계의 주파수 목록이 없습니다."))?;
        let frequency_index = frequencies.iter().position(|value| *value == region["frequency_hz"])
            .ok_or(Error::Integrity("선택한 기록 주파수가 다음 전계의 실제 기록에 없습니다."))?;
        let positions: Vec<f64> = serde_json::from_value(model["coordinates_mm"][normal].clone())?;
        let first = positions.first().copied().ok_or(Error::Integrity("다음 전계의 원래 좌표 축이 비어 있습니다."))?;
        let last = positions.last().copied().unwrap_or(first);
        let bounds = if *component == normal
        {
            let axis = AXES.iter().position(|axis| *axis == normal).ok_or(Error::Integrity("전계 축이 다릅니다."))?;
            let recording = &plan["case"]["projection"]["field_recording"];
            let starts: [usize;3] = serde_json::from_value(recording["start_indices"].clone())?;
            let stops: [usize;3] = serde_json::from_value(recording["stop_indices"].clone())?;
            let lines: Vec<f64> = serde_json::from_value(plan["case"]["native"]["mesh_mm"][axis].clone())?;
            [*lines.get(starts[axis]).ok_or(Error::Integrity("다음 기록 시작 격자선이 없습니다."))?,
                *lines.get(stops[axis]+1).ok_or(Error::Integrity("다음 기록의 마지막 Yee 격자선이 없습니다."))?]
        }
        else
        {
            [first,last]
        };
        if !(bounds[0]-1e-9..=bounds[1]+1e-9).contains(&plane)
        {
            return Err(Error::Geometry("원래 단면 위치가 현재 기록의 범위를 벗어났습니다."));
        }
        let index = positions.iter().enumerate().min_by(|a,b| (a.1-plane).abs().total_cmp(&(b.1-plane).abs()))
            .map(|(index,_)| index).ok_or(Error::Integrity("다음 전계의 단면 좌표를 찾을 수 없습니다."))?;
        let mut roi = serde_json::Map::new();
        for (label,axis) in ["u","v"].into_iter().zip(AXES.into_iter().filter(|axis| *axis != normal))
        {
            let values: Vec<f64> = serde_json::from_value(model["coordinates_mm"][axis].clone())?;
            let [lower,upper]: [f64;2] = serde_json::from_value(region["bounds_mm"][axis].clone())?;
            let start = values.partition_point(|value| *value < lower-1e-9);
            let stop = values.partition_point(|value| *value <= upper+1e-9);
            if start >= stop
            {
                return Err(Error::Geometry("원래 물리 영역에 해당하는 다음 Yee 표본이 없습니다."));
            }
            roi.insert(format!("{label}_start"),json!(start));
            roi.insert(format!("{label}_count"),json!(stop-start));
        }
        Ok(json!({"monitor_id":region["monitor_id"],"component":component,"frequency_index":frequency_index,
            "plane":{"normal_axis":normal,"index":index},"roi":roi}))
    }
}

/// @brief 확인한 전계 단면의 실제 좌표에서 이후 모든 후보에 사용할 원래 물리 범위를 고정한다.
pub(super) fn anchor(page: &Value) -> Result<Value>
{
    let mut bounds = serde_json::Map::new();
    for (axis,name) in [("u_axis","u_coordinates_mm"),("v_axis","v_coordinates_mm")]
    {
        let key = page[axis].as_str().ok_or(Error::Integrity("전계 단면의 실제 두 축을 찾지 못했습니다."))?;
        let coords = page[name].as_array().filter(|values| !values.is_empty())
            .ok_or(Error::Integrity("선택한 전계 단면의 기록 좌표가 비어 있습니다."))?;
        bounds.insert(key.to_owned(),json!([coords[0],coords[coords.len()-1]]));
    }
    let selection = &page["selection"];
    Ok(json!({"monitor_id":selection["monitor_id"],"component":selection["component"],
        "frequency_hz":page["frequency_hz"],"normal_axis":selection["plane"]["normal_axis"],"plane_mm":page["normal_position_mm"],
        "bounds_mm":bounds}))
}

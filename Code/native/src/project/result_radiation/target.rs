//! @brief 계산 스냅샷의 목표를 같은 급전의 직접 방사 표본에서 평가한다.

use super::{PinnedRadiation, metric_number, polarization::{analyze, norm}};
use crate::{Error, Result, canonical_hash};
use serde_json::{Value, json};

pub(crate) fn targets(document: &Value) -> Vec<Value>
{
    document["targets"].as_array().into_iter().flatten().filter(|item| item["observation"].is_object())
        .map(|target| json!({"id":target["id"],"name":target["name"]})).collect()
}

pub(super) fn observation(data: &PinnedRadiation<'_>, target_id: &Value) -> Result<Value>
{
    let target = data.document["targets"].as_array().and_then(|items| items.iter().find(|item|
        item["id"] == *target_id && item["observation"].is_object()))
        .ok_or(Error::Conflict("이 계산의 원본 개정에 선택한 방사 관측 목표가 없습니다."))?;
    let point = &target["observation"];
    let mut result = json!({"target_id":target["id"],"target_revision_id":target["revision_id"],"target_hash":canonical_hash(target)?,
        "name":target["name"],"observation":point,"source_refs":target["source_refs"],"polarization_convention":"rfad.polarization.openems/0.1",
        "physics_validated":false,"gain_dbi":null,"value_state":"unrecorded","status":"not_evaluated"});
    let unresolved = |mut payload: Value, reason| {
        payload["reason"] = json!(reason);
        Ok(payload)
    };
    let (Some(frequency),Some(theta),Some(phi),Some(component)) = (point["frequency"]["value_si"].as_f64(),
        point["theta_deg"].as_f64(),point["phi_deg"].as_f64(),point["polarization"].as_str()) else
    {
        return unresolved(result,"관측 주파수, 방향 또는 편파가 미정입니다.");
    };
    if target["port_id"] != data.network["port_ids"][0] || target["reference_plane"].is_null()
        || target["reference_plane"] != data.network["reference_planes"][0]
        || target["reference_impedance"]["value_si"].as_f64() != data.network["z0_ohm"][0][0][0].as_f64()
    {
        return unresolved(result,"목표 포트, 기준면 또는 Z0가 해석의 급전 조건과 다르거나 미정입니다.");
    }
    let values = &data.observations;
    let (Some(frame),Some(theta_index),Some(phi_index)) = (values.frames.iter().find(|row| row.frequency_hz == frequency),
        values.theta_deg.iter().position(|v| *v == theta),values.phi_deg.iter().position(|v| *v == phi)) else
    {
        return unresolved(result,"요청한 Hz와 theta/phi의 정확한 기록 표본이 없습니다.");
    };
    let index = theta_index*values.phi_deg.len()+phi_index;
    let power = frame.normalized[index];
    let [et,ep] = [frame.electric[0][index],frame.electric[1][index]];
    let mut fraction = 1.;
    if component != "total" && power > 0.
    {
        let scale = et.iter().chain(&ep).map(|value| value.abs()).fold(0.,f64::max);
        if scale == 0.
        {
            return unresolved(result,"편파를 계산할 유효한 복소 전계가 없습니다.");
        }
        let [t,p] = [et.map(|v| v/scale),ep.map(|v| v/scale)];
        let selected = match component
        {
            "theta" => t,
            "phi" => p,
            "rhcp" => analyze(t,p,phi)?.right,
            "lhcp" => analyze(t,p,phi)?.left,
            _ => return Err(Error::Integrity("방사 목표의 기록 편파가 유효하지 않습니다.")),
        };
        fraction = (norm(selected)/norm(t).hypot(norm(p))).min(1.);
    }
    let gain = if fraction > 0. && power > 0.
    {
        Some(metric_number(&frame.metrics,"realized_gain_dbi")?+10.*power.log10()+20.*fraction.log10())
    }
    else
    {
        None
    };
    let status = match point["minimum_gain_dbi"].as_f64()
    {
        None => "recorded",
        Some(minimum) if gain.is_some_and(|value| value >= minimum) => "conditional",
        Some(_) => "fail",
    };
    result["gain_dbi"] = json!(gain);
    result["value_state"] = json!(if gain.is_some() {"finite"} else {"negative_infinity"});
    result["status"] = json!(status);
    result["reason"] = json!("기록한 단일 방향의 계산값입니다.");
    Ok(result)
}

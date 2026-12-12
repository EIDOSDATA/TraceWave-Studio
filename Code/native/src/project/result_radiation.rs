//! @brief 봉인한 RF 결과의 직접 각도, 편파와 3차원 표시 페이지를 만든다.

mod polarization;
mod projection;
mod target;
mod pattern;

use crate::solver::RadiationObservations;
use crate::{Error, Result, canonical_bytes};
use polarization::{analyze, convention, norm};
use projection::{projection, supported_floor};
use serde_json::{Value, json};

pub(super) use target::targets;
pub(super) use pattern::from_observations;
pub use pattern::{RadiationObservable, RadiationPattern, RadiationSample};
pub use projection::RadiationSurfacePoint;

const PAGE_BYTES: usize = 128 * 1024;
const ARRAYS: [&str; 7] = ["theta_deg","e_theta","e_phi","normalized_power","directivity","polarization","projection"];

pub(super) struct Options<'a>
{
    frequency: usize,
    offset: usize,
    limit: usize,
    observable: &'a str,
    scale: &'a str,
    basis: &'a str,
    floor: f64,
}

pub(super) struct PinnedRadiation<'a>
{
    pub source: &'a Value,
    pub pin: &'a Value,
    pub snapshot: &'a Value,
    pub document: &'a Value,
    pub states: Value,
    pub network: &'a Value,
    pub reference: Value,
    pub recording: Value,
    pub observations: RadiationObservations,
}

impl<'a> Options<'a>
{
    pub(super) fn read(data: &'a Value) -> Result<Self>
    {
        let number = |key, default| data.get(key).map_or(Some(default), Value::as_i64)
            .ok_or(Error::Resource("주파수와 theta 페이지 범위를 확인하십시오."));
        let [frequency,offset,limit] = [number("frequency_index",0)?,number("theta_offset",0)?,number("theta_limit",5)?];
        if !(0..3).contains(&frequency) || offset < 0 || !(1..=5).contains(&limit)
        {
            return Err(Error::Resource("주파수와 theta 페이지 범위를 확인하십시오."));
        }
        let label = |key, default| data.get(key).map_or(Some(default),Value::as_str)
            .ok_or(Error::Schema("방사 표시 기준은 유효한 이름이 필요합니다."));
        let observable = label("observable","total")?;
        let scale = label("display_scale","linear_amplitude")?;
        let basis = label("polarization_basis","theta_phi")?;
        let floor = data.get("floor_db").map_or(Some(-40.), Value::as_f64)
            .filter(supported_floor).ok_or(Error::Schema("방사 표시 dB 바닥은 -120에서 -10 사이여야 합니다."))?;
        if !matches!(observable,"total" | "e_theta" | "e_phi" | "rhcp" | "lhcp" | "directivity" | "gain" | "realized_gain")
            || !matches!(scale,"linear_amplitude" | "db_amplitude") || !matches!(basis,"theta_phi" | "theta_co" | "phi_co")
        {
            return Err(Error::Schema("지원하는 방사 관측량, 편파 기저와 표시 범위를 선택하십시오."));
        }
        Ok(Self {frequency:frequency as usize,offset:offset as usize,limit:limit as usize,observable,scale,basis,floor})
    }
}

/// @brief 동일 원거리장 원본에서 편파 및 표시 좌표를 전송 상한까지 반환한다.
pub(super) fn page(data: PinnedRadiation<'_>, options: Options<'_>, target_id: Option<&Value>) -> Result<Value>
{
    let theta = &data.observations.theta_deg;
    let phi = &data.observations.phi_deg;
    let frame = data.observations.frames.get(options.frequency).filter(|_| options.offset < theta.len())
        .ok_or(Error::Resource("기록하지 않은 주파수 또는 각도입니다."))?;
    let peak = frame.power_norm.iter().copied().fold(0.,f64::max).sqrt();
    let metric = match options.observable
    {
        "directivity" => Some(("directivity_linear","directivity_dbi")),
        "gain" => Some(("gain_linear","gain_dbi")),
        "realized_gain" => Some(("realized_gain_linear","realized_gain_dbi")),
        _ => None,
    };
    let directional = metric.map(|(linear,db)| -> Result<[f64;2]> {
        Ok([metric_number(&frame.metrics,linear)?,metric_number(&frame.metrics,db)?])
    }).transpose()?;
    let directivity = metric_number(&frame.metrics,"directivity_linear")?;
    let db_scale = options.scale == "db_amplitude";
    let range = if let Some([linear,db]) = directional
    {
        if db_scale {[db+options.floor,db]} else {[0.,linear]}
    }
    else if db_scale
    {
        [options.floor,0.]
    }
    else
    {
        [0.,1.]
    };
    let [co,cross] = match options.basis
    {
        "theta_co" => [Some("e_theta"),Some("e_phi")],
        "phi_co" => [Some("e_phi"),Some("e_theta")],
        _ => [None,None],
    };
    let mut result = json!({"profile":"rfad.result-radiation/0.1","source":data.source,"pin":data.pin,
        "reference_scope":data.network["conditions"]["reference_scope"],"artifact_id":data.source["artifact_id"],"snapshot":data.snapshot,
        "source_refs":[data.reference],"frequency_hz":data.recording["frequency_hz"],"frequency_index":options.frequency,"theta_offset":options.offset,
        "theta_count":theta.len(),"returned_count":0,"next_offset":options.offset,"phi_deg":data.recording["phi_deg"],
        "metrics":frame.metrics,"radius_m":data.observations.radius_m,"center_m":data.recording["center_m"],"power_unit":"W*s^2",
        "electric_field_unit":"V*s/m","absolute_power_w":null,"physics_validated":false,"status":"computed_unvalidated","states":data.states,
        "observable":options.observable,"display_scale":options.scale,"floor_db":options.floor,"normalization_basis":"sampled_total_field_peak",
        "normalization_peak_v_s_per_m":peak,"coordinate_unit":"dimensionless_display","color_range":range,
        "color_unit":if db_scale {if directional.is_some() {"dBi"} else {"dB"}} else {"1"},
        "directional_metric":metric.map(|_| options.observable),"polarization_basis":options.basis,"co_component":co,"cross_component":cross,
        "polarization_convention":convention(),"interpolation":"none","mesh_interpolation":"display_only"});
    for key in ARRAYS
    {
        result[key] = json!([]);
    }
    if let Some(target_id) = target_id
    {
        result["target_observation"] = target::observation(&data,target_id)?;
    }
    let limit = (options.offset + options.limit).min(theta.len());
    for index in options.offset..limit
    {
        let mut polar = Vec::with_capacity(phi.len());
        let mut projected = Vec::with_capacity(phi.len());
        let row = index*phi.len()..(index+1)*phi.len();
        for (sample,&azimuth) in row.clone().zip(phi)
        {
            let [e_theta,e_phi] = [frame.electric[0][sample],frame.electric[1][sample]];
            let polarized = analyze(e_theta,e_phi,azimuth)?;
            let amplitude = match options.observable
            {
                "e_theta" => norm(e_theta),
                "e_phi" => norm(e_phi),
                "rhcp" => norm(polarized.right),
                "lhcp" => norm(polarized.left),
                _ => frame.power_norm[sample].sqrt(),
            } / peak;
            let mut point = projection(amplitude,theta[index],azimuth,db_scale,options.floor);
            if let Some([linear,db]) = directional
            {
                let quantity = frame.normalized[sample]*linear;
                let value_db = (quantity > 0.).then(|| 10.*quantity.log10());
                point["quantity_linear"] = json!(quantity);
                point["quantity_db"] = json!(value_db);
                point["quantity_db_state"] = json!(if value_db.is_some() {"finite"} else {"negative_infinity"});
                point["color"] = json!(if db_scale {value_db.map_or(db+options.floor,|value| value.max(db+options.floor))} else {quantity});
            }
            polar.push(polarized.report);
            projected.push(point);
        }
        let values = [json!(theta[index]),json!(frame.electric[0][row.clone()]),json!(frame.electric[1][row.clone()]),
            json!(frame.normalized[row.clone()]),json!(frame.normalized[row].iter().map(|value| value*directivity).collect::<Vec<_>>()),
            json!(polar),json!(projected)];
        for (key,value) in ARRAYS.into_iter().zip(values)
        {
            array(&mut result,key)?.push(value);
        }
        result["returned_count"] = json!(index+1-options.offset);
        result["next_offset"] = json!((index+1 < theta.len()).then_some(index+1));
        if canonical_bytes(&result)?.len() > PAGE_BYTES
        {
            if index == options.offset
            {
                return Err(Error::Resource("한 각도 행이 방사 표시 전송 상한을 초과했습니다."));
            }
            for key in ARRAYS
            {
                array(&mut result,key)?.pop();
            }
            result["returned_count"] = json!(index-options.offset);
            result["next_offset"] = json!(index);
            break;
        }
    }
    Ok(result)
}

fn array<'a>(value: &'a mut Value,key: &str) -> Result<&'a mut Vec<Value>>
{
    value[key].as_array_mut().ok_or(Error::Integrity("방사 표시 페이지의 원래 행 배열이 없습니다."))
}

fn metric_number(metrics: &Value,key: &str) -> Result<f64>
{
    metrics[key].as_f64().filter(|value| value.is_finite()).ok_or(Error::Integrity("봉인한 방사의 유한 관측 지표가 없습니다."))
}

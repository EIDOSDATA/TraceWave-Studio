//! @brief 봉인한 NF2FF HDF5에서 공개 방사 페이지와 펄스 전력 지표를 읽는다.

use super::super::{Complex, spectrum, waveform_bytes};
use crate::{Error, Result, canonical_bytes};
use hdf5_pure::{AttrValue, Datatype, File, make_f64_type};
use serde_json::{Value, json};
use uuid::Uuid;

const RESPONSE_LIMIT: usize = 128 * 1024;
const METADATA_ERROR: Error = Error::Integrity("NF2FF HDF5의 좌표·주파수·물성 메타데이터가 봉인 계획과 다릅니다.");

pub(crate) struct RadiationPage
{
    pub frequency: usize,
    pub offset: usize,
    pub limit: usize,
}

/** @brief 첫 여기의 원거리장 파일과 실제 포트 파형에서 기존 공개 방사 차트를 복원한다. */
pub(crate) fn radiation_chart(id: Uuid, snapshot: &Value, recording: &Value, page: RadiationPage,
    bytes: Vec<u8>, waveforms: [&[u8]; 2], resistance: f64) -> Result<Value>
{
    let frequency_hz = axis(recording, "frequency_hz", 3)?;
    let theta = axis(recording, "theta_deg", 37)?;
    let phi = axis(recording, "phi_deg", 72)?;
    if page.frequency >= frequency_hz.len() || page.offset >= theta.len() || !(1..=5).contains(&page.limit)
    {
        return Err(Error::Resource("기록한 방사 주파수 또는 theta 페이지의 범위를 벗어났습니다."));
    }
    if recording["schema"] != "rfad.nf2ff-recording/0.1" || recording["radius_m"] != 1.
    {
        return Err(METADATA_ERROR);
    }
    let file = File::from_bytes(bytes).map_err(|_| Error::Integrity("봉인한 NF2FF HDF5를 해석할 수 없습니다."))?;
    check_axis(&file, "Mesh/theta", &theta.iter().map(|value| value.to_radians()).collect::<Vec<_>>())?;
    check_axis(&file, "Mesh/phi", &phi.iter().map(|value| value.to_radians()).collect::<Vec<_>>())?;
    check_axis(&file, "Mesh/r", &[1.])?;
    let group = file.group("nf2ff").map_err(|_| METADATA_ERROR)?;
    let attributes = group.attrs().map_err(|_| METADATA_ERROR)?;
    let Some(AttrValue::F32Array(recorded)) = attributes.get("Frequency") else
    {
        return Err(METADATA_ERROR);
    };
    check_values(recorded, &frequency_hz)?;
    let metric = |name| match attributes.get(name)
    {
        Some(AttrValue::F64Array(values)) if values.len() == frequency_hz.len() => Ok(values[page.frequency]),
        _ => Err(METADATA_ERROR),
    };
    let directivity_linear = metric("Dmax")?;
    let metrics = metrics(metric("Prad")?, directivity_linear, frequency_hz[page.frequency], waveforms, resistance)?;
    let shape = [theta.len(), phi.len()];
    let e_theta = read_pattern(&file, "E_theta", page.frequency, shape)?;
    let e_phi = read_pattern(&file, "E_phi", page.frequency, shape)?;
    let norm = e_theta.iter().zip(&e_phi).map(|(theta, phi)| theta.iter().chain(phi).map(|v| v * v).sum::<f64>())
        .collect::<Vec<_>>();
    let peak = norm.iter().copied().fold(0., f64::max);
    if !peak.is_finite() || peak <= 0.
    {
        return Err(Error::Solver("원거리장 패턴의 유한한 최대 전력이 필요합니다."));
    }
    let stop = (page.offset + page.limit).min(theta.len());
    let start_index = page.offset * phi.len();
    let stop_index = stop * phi.len();
    let normalized: Vec<_> = norm[start_index..stop_index].iter().map(|value| value / peak).collect();
    let directivity: Vec<_> = normalized.iter().map(|value| value * directivity_linear).collect();
    let value = json!({"profile":"rfad.radiation-chart/0.1","artifact_id":id,"snapshot":snapshot,
        "frequency_hz":frequency_hz,"frequency_index":page.frequency,"theta_offset":page.offset,"theta_count":theta.len(),
        "returned_count":stop - page.offset,"next_offset":(stop < theta.len()).then_some(stop),
        "theta_deg":&recording["theta_deg"].as_array().ok_or(METADATA_ERROR)?[page.offset..stop],"phi_deg":recording["phi_deg"],
        "metrics":metrics,"radius_m":recording["radius_m"],"center_m":recording["center_m"],
        "power_unit":"W*s^2","electric_field_unit":"V*s/m","absolute_power_w":null,"physics_validated":false,
        "status":"computed_unvalidated","e_theta":e_theta[start_index..stop_index].chunks_exact(phi.len()).collect::<Vec<_>>(),
        "e_phi":e_phi[start_index..stop_index].chunks_exact(phi.len()).collect::<Vec<_>>(),
        "normalized_power":normalized.chunks_exact(phi.len()).collect::<Vec<_>>(),
        "directivity":directivity.chunks_exact(phi.len()).collect::<Vec<_>>()});
    if canonical_bytes(&value)?.len() > RESPONSE_LIMIT
    {
        return Err(Error::Resource("방사 패턴 페이지가 전송 상한을 초과했습니다."));
    }
    Ok(value)
}

fn axis(recording: &Value, key: &str, limit: usize) -> Result<Vec<f64>>
{
    let values = recording[key].as_array().filter(|values| (1..=limit).contains(&values.len())).ok_or(METADATA_ERROR)?;
    values.iter().map(|value| value.as_f64().filter(|value| value.is_finite()).ok_or(METADATA_ERROR)).collect()
}

fn check_axis(file: &File, name: &str, expected: &[f64]) -> Result<()>
{
    let dataset = file.dataset(name).map_err(|_| METADATA_ERROR)?;
    if dataset.shape().map_err(|_| METADATA_ERROR)? != [expected.len() as u64]
    {
        return Err(METADATA_ERROR);
    }
    check_values(&dataset.read_f32().map_err(|_| METADATA_ERROR)?, expected)
}

fn check_values(observed: &[f32], expected: &[f64]) -> Result<()>
{
    if observed.len() != expected.len() || observed.iter().zip(expected).any(|(&actual, &target)|
        !actual.is_finite() || (f64::from(actual) - target).abs() > target.abs().max(1.) * 1e-6)
    {
        return Err(METADATA_ERROR);
    }
    Ok(())
}

fn read_pattern(file: &File, component: &str, index: usize, shape: [usize; 2]) -> Result<Vec<Complex>>
{
    let dataset = file.dataset(&format!("nf2ff/{component}/FD/f{index}")).map_err(|_| METADATA_ERROR)?;
    if dataset.shape().map_err(|_| METADATA_ERROR)? != shape.map(|n| n as u64)
    {
        return Err(METADATA_ERROR);
    }
    let Datatype::Compound {size:16, members} = dataset.datatype().map_err(|_| METADATA_ERROR)? else
    {
        return Err(METADATA_ERROR);
    };
    if members.len() != 2 || members.iter().zip([("r",0),("i",8)]).any(|(member,(name,offset))|
        member.name != name || member.byte_offset != offset || member.datatype != make_f64_type())
    {
        return Err(METADATA_ERROR);
    }
    let raw = dataset.read_raw().map_err(|_| METADATA_ERROR)?;
    if raw.len() != shape[0] * shape[1] * 16
    {
        return Err(METADATA_ERROR);
    }
    raw.chunks_exact(16).map(|record| {
        let real = f64::from_le_bytes(record[..8].try_into().map_err(|_| METADATA_ERROR)?);
        let imag = f64::from_le_bytes(record[8..].try_into().map_err(|_| METADATA_ERROR)?);
        if !real.is_finite() || !imag.is_finite()
        {
            return Err(Error::Solver("원거리장 복소 표본은 유한해야 합니다."));
        }
        Ok([real,imag])
    }).collect()
}

fn metrics(radiated: f64, directivity: f64, frequency: f64, waveforms: [&[u8]; 2], resistance: f64) -> Result<Value>
{
    let [voltage, current] = [spectrum(&waveform_bytes(waveforms[0])?, frequency), spectrum(&waveform_bytes(waveforms[1])?, frequency)];
    let accepted = 0.5 * (voltage[0] * current[0] + voltage[1] * current[1]);
    let [real,imag] = std::array::from_fn(|index| 0.5 * (voltage[index] + resistance * current[index]));
    let incident = 0.5 * real.hypot(imag).powi(2) / resistance;
    let efficiency = radiated / accepted;
    let gain = directivity * efficiency;
    let realized = directivity * radiated / incident;
    if [radiated,accepted,incident,directivity,efficiency,gain,realized].iter().any(|value| !value.is_finite() || *value <= 0.)
        || real.hypot(imag) <= 1e-18
    {
        return Err(Error::Solver("방사 전력 지표에 유한한 양수와 충분한 입사파가 필요합니다."));
    }
    let status = if radiated > accepted || accepted > incident {"requires_review"} else {"nonnegative_loss"};
    Ok(json!({"radiated_power_w_s2":radiated,"accepted_power_w_s2":accepted,"incident_power_w_s2":incident,
        "radiation_efficiency":efficiency,"directivity_linear":directivity,"directivity_dbi":10. * directivity.log10(),
        "gain_linear":gain,"gain_dbi":10. * gain.log10(),"realized_gain_linear":realized,"realized_gain_dbi":10. * realized.log10(),
        "power_balance_status":status,"physics_validated":false,"absolute_power_w":null,
        "normalization":"pulse_fourier_spectrum_common_squared_time_scale"}))
}

//! @brief 봉인한 NF2FF HDF5에서 공개 방사 페이지와 펄스 전력 지표를 읽는다.

use super::super::{Complex, Waveform, spectrum, waveform_bytes};
use super::super::hdf::{Precision, complex_values};
use crate::{Error, Result, canonical_bytes};
use hdf5_pure::{AttrValue, File};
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

pub(crate) struct RadiationObservations
{
    pub theta_deg: Vec<f64>,
    pub phi_deg: Vec<f64>,
    pub radius_m: f64,
    pub frames: Vec<RadiationFrame>,
}

pub(crate) struct RadiationFrame
{
    pub frequency_hz: f64,
    pub power_norm: Vec<f64>,
    pub normalized: Vec<f64>,
    pub metrics: Value,
    pub electric: [Vec<Complex>; 2],
}

struct RadiationGrid
{
    frequency_hz: Vec<f64>,
    theta: Vec<f64>,
    phi: Vec<f64>,
}

struct RadiationFile
{
    grid: RadiationGrid,
    file: File,
    radiated: Vec<f64>,
    directivity: Vec<f64>,
}

/** @brief 첫 여기의 원거리장 파일과 실제 포트 파형에서 기존 공개 방사 차트를 복원한다. */
pub(crate) fn radiation_chart(id: Uuid, snapshot: &Value, recording: &Value, page: RadiationPage,
    bytes: Vec<u8>, waveforms: [&[u8]; 2], resistance: f64) -> Result<Value>
{
    let grid = RadiationGrid::read(recording)?;
    if page.frequency >= grid.frequency_hz.len() || page.offset >= grid.theta.len() || !(1..=5).contains(&page.limit)
    {
        return Err(Error::Resource("기록한 방사 주파수 또는 theta 페이지의 범위를 벗어났습니다."));
    }
    let file = RadiationFile::read(recording,grid,bytes)?;
    let drive = [waveform_bytes(waveforms[0])?,waveform_bytes(waveforms[1])?];
    let frame = file.frame(page.frequency,[&drive[0],&drive[1]],resistance)?;
    let theta_count = file.grid.theta.len();
    let phi_count = file.grid.phi.len();
    let stop = (page.offset + page.limit).min(theta_count);
    let tile = page.offset * phi_count..stop * phi_count;
    let normalized = &frame.normalized[tile.clone()];
    let directivity: Vec<_> = normalized.iter().map(|value| value * file.directivity[page.frequency]).collect();
    let value = json!({"profile":"rfad.radiation-chart/0.1","artifact_id":id,"snapshot":snapshot,
        "frequency_hz":file.grid.frequency_hz,"frequency_index":page.frequency,"theta_offset":page.offset,"theta_count":theta_count,
        "returned_count":stop - page.offset,"next_offset":(stop < theta_count).then_some(stop),
        "theta_deg":&recording["theta_deg"].as_array().ok_or(METADATA_ERROR)?[page.offset..stop],"phi_deg":recording["phi_deg"],
        "metrics":frame.metrics,"radius_m":recording["radius_m"],"center_m":recording["center_m"],
        "power_unit":"W*s^2","electric_field_unit":"V*s/m","absolute_power_w":null,"physics_validated":false,
        "status":"computed_unvalidated","e_theta":frame.electric[0][tile.clone()].chunks_exact(phi_count).collect::<Vec<_>>(),
        "e_phi":frame.electric[1][tile].chunks_exact(phi_count).collect::<Vec<_>>(),
        "normalized_power":normalized.chunks_exact(phi_count).collect::<Vec<_>>(),
        "directivity":directivity.chunks_exact(phi_count).collect::<Vec<_>>()});
    if canonical_bytes(&value)?.len() > RESPONSE_LIMIT
    {
        return Err(Error::Resource("방사 패턴 페이지가 전송 상한을 초과했습니다."));
    }
    Ok(value)
}

/// @brief 연구가 한 번 연 HDF5와 포트 파형에서 모든 기록 주파수의 구면 표본을 읽는다.
pub(crate) fn radiation_observations(recording: &Value, bytes: Vec<u8>, waveforms: [&[u8]; 2], resistance: f64)
    -> Result<RadiationObservations>
{
    let file = RadiationFile::read(recording,RadiationGrid::read(recording)?,bytes)?;
    let drive = [waveform_bytes(waveforms[0])?,waveform_bytes(waveforms[1])?];
    let frames = (0..file.grid.frequency_hz.len()).map(|index| file.frame(index,[&drive[0],&drive[1]],resistance))
        .collect::<Result<_>>()?;
    Ok(RadiationObservations {theta_deg:file.grid.theta,phi_deg:file.grid.phi,radius_m:1.,frames})
}

impl RadiationGrid
{
    fn read(recording: &Value) -> Result<Self>
    {
        Ok(Self {frequency_hz:axis(recording,"frequency_hz",3)?,theta:axis(recording,"theta_deg",37)?,
            phi:axis(recording,"phi_deg",72)?})
    }
}

impl RadiationFile
{
    fn read(recording: &Value, grid: RadiationGrid, bytes: Vec<u8>) -> Result<Self>
    {
        if recording["schema"] != "rfad.nf2ff-recording/0.1" || recording["radius_m"] != 1.
        {
            return Err(METADATA_ERROR);
        }
        let file = File::from_bytes(bytes).map_err(|_| Error::Integrity("봉인한 NF2FF HDF5를 해석할 수 없습니다."))?;
        check_axis(&file,"Mesh/theta",&grid.theta.iter().map(|value| value.to_radians()).collect::<Vec<_>>())?;
        check_axis(&file,"Mesh/phi",&grid.phi.iter().map(|value| value.to_radians()).collect::<Vec<_>>())?;
        check_axis(&file,"Mesh/r",&[1.])?;
        let attributes = file.group("nf2ff").map_err(|_| METADATA_ERROR)?.attrs().map_err(|_| METADATA_ERROR)?;
        let Some(AttrValue::F32Array(recorded)) = attributes.get("Frequency") else
        {
            return Err(METADATA_ERROR);
        };
        check_values(recorded,&grid.frequency_hz)?;
        let attribute = |name| match attributes.get(name)
        {
            Some(AttrValue::F64Array(values)) if values.len() == grid.frequency_hz.len() => Ok(values.clone()),
            _ => Err(METADATA_ERROR),
        };
        let radiated = attribute("Prad")?;
        let directivity = attribute("Dmax")?;
        Ok(Self {grid,file,radiated,directivity})
    }

    fn frame(&self,index: usize,drive: [&Waveform; 2],resistance: f64) -> Result<RadiationFrame>
    {
        let frequency_hz = self.grid.frequency_hz[index];
        let metrics = metrics(self.radiated[index],self.directivity[index],frequency_hz,drive,resistance)?;
        let shape = [self.grid.theta.len(),self.grid.phi.len()];
        let e_theta = read_pattern(&self.file,"E_theta",index,shape)?;
        let e_phi = read_pattern(&self.file,"E_phi",index,shape)?;
        let power_norm: Vec<_> = e_theta.iter().zip(&e_phi).map(|(theta,phi)|
            theta.iter().chain(phi).map(|value| value*value).sum::<f64>()).collect();
        let peak = power_norm.iter().copied().fold(0.,f64::max);
        if !peak.is_finite() || peak <= 0.
        {
            return Err(Error::Solver("원거리장 패턴의 유한한 최대 전력이 필요합니다."));
        }
        let normalized = power_norm.iter().map(|value| value/peak).collect();
        Ok(RadiationFrame {frequency_hz,power_norm,normalized,metrics,electric:[e_theta,e_phi]})
    }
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
    let values = complex_values(&dataset, &shape.map(|n| n as u64), Precision::Double)?;
    if values.iter().flatten().any(|value| !value.is_finite())
    {
        return Err(Error::Solver("원거리장 복소 표본은 유한해야 합니다."));
    }
    Ok(values)
}

fn metrics(radiated: f64, directivity: f64, frequency: f64, [u,i]: [&Waveform; 2], resistance: f64) -> Result<Value>
{
    let [voltage, current] = [spectrum(u,frequency),spectrum(i,frequency)];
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

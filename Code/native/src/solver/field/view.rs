//! @brief 봉인한 내부 E/H의 성분별 Yee 좌표와 단면 표본을 조회한다.

mod flux;

use super::super::{Complex, hdf::{Precision, complex_values}, increasing};
use super::{ELECTRIC_FILE, LEGACY_PLANE_SCHEMA, MAGNETIC_FILE, MAX_FIELD_POINTS, REGION_SCHEMA};
use crate::{Error, Result};
use hdf5_pure::{AttrValue, File, Layout, make_f64_type};
use serde::Deserialize;
use serde_json::{Value, json};

const AXES: [char; 3] = ['x','y','z'];
const FORMAT: Error = Error::Integrity("내부 필드 HDF5의 격자·주파수·자료 형식이 기록 계획과 다릅니다.");

#[derive(Clone, Copy)]
pub(crate) enum FieldMonitor
{
    Electric,
    Magnetic,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FieldPage
{
    pub monitor_id: String,
    frequency_index: usize,
    component: char,
    plane: Plane,
    roi: Window,
    stride: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plane
{
    normal_axis: char,
    index: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Window
{
    u_start: usize,
    u_count: usize,
    v_start: usize,
    v_count: usize,
}

pub(crate) struct FieldSamples
{
    monitor: FieldMonitor,
    source: Value,
    shape: [usize; 3],
    frequency_hz: f64,
    primary_mm: [Vec<f64>; 3],
    component_axis_mm: [Vec<f64>; 3],
    data: Vec<Complex>,
}

impl FieldMonitor
{
    pub(crate) fn named(name: &str) -> Result<Self>
    {
        match name
        {
            "probe_electric" => Ok(Self::Electric),
            "probe_magnetic" => Ok(Self::Magnetic),
            "electric" | "material_current" | "total_current" =>
                Err(Error::MissingArtifact("이 실행에는 선택한 내부 손실 필드가 기록되지 않았습니다.")),
            _ => Err(Error::Schema("지원하지 않는 내부 필드 모니터입니다.")),
        }
    }

    pub(crate) fn file(self) -> &'static str
    {
        match self
        {
            Self::Electric => ELECTRIC_FILE,
            Self::Magnetic => MAGNETIC_FILE,
        }
    }

    pub(crate) fn recording(self, field: &Value) -> &Value
    {
        match self
        {
            Self::Electric => field,
            Self::Magnetic => &field["magnetic"],
        }
    }

    fn magnetic(self) -> bool
    {
        matches!(self, Self::Magnetic)
    }

    fn description(self) -> (&'static str, &'static str, &'static str, &'static str, &'static str)
    {
        match self
        {
            Self::Electric => ("probe_electric","지정 영역의 전기장 E","E","V*s/m","primary_Yee_electric_edge_midpoints"),
            Self::Magnetic => ("probe_magnetic","지정 영역의 자기장 H","H","A*s/m","dual_Yee_magnetic_edges"),
        }
    }
}

impl FieldSamples
{
    /// @brief 기록 계획, 보존 격자선과 실제 HDF5를 대조하고 제한된 복소 배열을 읽는다.
    pub(crate) fn read(monitor: FieldMonitor, recording: &Value, mesh: &[Vec<f64>; 3], source: Value, bytes: Vec<u8>) -> Result<Self>
    {
        let magnetic = monitor.magnetic();
        if recording["dump_mode"] != 0 || recording["dump_type"] != if magnetic {11} else {10}
            || !(recording["schema"] == REGION_SCHEMA || !magnetic && recording["schema"] == LEGACY_PLANE_SCHEMA)
        {
            return Err(FORMAT);
        }
        let starts: [usize; 3] = serde_json::from_value(recording["start_indices"].clone()).map_err(|_| FORMAT)?;
        let stops: [usize; 3] = serde_json::from_value(recording["stop_indices"].clone()).map_err(|_| FORMAT)?;
        let frequency_hz = recording["frequency_hz"].as_array().filter(|values| values.len() == 1)
            .and_then(|values| values[0].as_f64()).filter(|frequency| frequency.is_finite() && *frequency > 0.).ok_or(FORMAT)?;
        if mesh.iter().enumerate().any(|(axis, lines)| !(3..=257).contains(&lines.len()) || !increasing(lines)
            || starts[axis] > stops[axis] || stops[axis] >= lines.len() - 1)
        {
            return Err(FORMAT);
        }
        let shape: [usize; 3] = std::array::from_fn(|axis| stops[axis] - starts[axis] + 1);
        if shape.iter().product::<usize>() > MAX_FIELD_POINTS || recording["point_count"] != shape.iter().product::<usize>()
        {
            return Err(Error::Resource("내부 필드는 최대 4096개 기록점까지 조회합니다."));
        }
        let file = File::from_bytes(bytes).map_err(|_| FORMAT)?;
        let root = file.root().attrs().map_err(|_| FORMAT)?;
        if !matches!(root.get("openEMS_HDF5_version"), Some(AttrValue::F64(value)) if *value == 0.3)
            || !matches!(root.get("dual_mesh"), Some(AttrValue::U8(value)) if (*value == 1) == magnetic && *value <= 1)
            || !matches!(root.get("dump_type"), Some(AttrValue::I32(value)) if *value == i32::from(magnetic))
        {
            return Err(Error::Version("계획과 같은 openEMS 0.3 복소 E/H 기록 파일이 필요합니다."));
        }
        let mesh_group = file.group("Mesh").map_err(|_| FORMAT)?;
        let attributes = mesh_group.attrs().map_err(|_| FORMAT)?;
        if !matches!(attributes.get("mesh_scaling"), Some(AttrValue::F64(value)) if *value == 0.001)
            || !matches!(attributes.get("mesh_type"), Some(AttrValue::I32(0)))
        {
            return Err(FORMAT);
        }
        let mut primary_mm: [Vec<f64>; 3] = std::array::from_fn(|_| Vec::new());
        let mut component_axis_mm: [Vec<f64>; 3] = std::array::from_fn(|_| Vec::new());
        for axis in 0..3
        {
            let dataset = file.dataset(&format!("Mesh/{}", AXES[axis])).map_err(|_| FORMAT)?;
            if dataset.shape().map_err(|_| FORMAT)? != [shape[axis] as u64] || dataset.datatype().map_err(|_| FORMAT)? != make_f64_type()
                || !matches!(dataset.layout().map_err(|_| FORMAT)?, Layout::Contiguous {..}) || !dataset.filters().is_empty()
            {
                return Err(FORMAT);
            }
            let values = dataset.read_f64().map_err(|_| FORMAT)?;
            let values: Vec<_> = values.into_iter().map(|metres| metres * 1000.).collect();
            let lines = &mesh[axis][starts[axis]..=stops[axis] + 1];
            let expected: Vec<_> = if magnetic
            {
                lines.windows(2).map(|pair| (pair[0] + pair[1]) * 0.5).collect()
            }
            else
            {
                lines[..shape[axis]].to_vec()
            };
            if !increasing(&values) || values.len() != expected.len() || values.iter().zip(&expected).any(|(actual, planned)| (actual - planned).abs() > 1e-9)
                || recording["start_mm"][axis].as_f64().is_none_or(|value| (value - expected[0]).abs() > 1e-9)
                || recording["stop_mm"][axis].as_f64().is_none_or(|value| (value - expected[shape[axis] - 1]).abs() > 1e-9)
            {
                return Err(FORMAT);
            }
            component_axis_mm[axis] = if magnetic
            {
                lines[..shape[axis]].to_vec()
            }
            else
            {
                values.iter().zip(values.iter().skip(1).chain(lines.last())).map(|(left,right)| (left + right) * 0.5).collect()
            };
            primary_mm[axis] = values;
        }
        let fd = file.group("FieldData/FD").map_err(|_| FORMAT)?;
        if !matches!(fd.attrs().map_err(|_| FORMAT)?.get("frequency"), Some(AttrValue::F64Array(values)) if values == &[frequency_hz])
        {
            return Err(FORMAT);
        }
        let dataset = fd.dataset("f0").map_err(|_| FORMAT)?;
        let attrs = dataset.attrs().map_err(|_| FORMAT)?;
        if !matches!(attrs.get("d_order"), Some(AttrValue::VarLenString(value)) if value == "NXYZ")
            || !matches!(attrs.get("frequency"), Some(AttrValue::F64(value)) if *value == frequency_hz)
            || !matches!(dataset.layout().map_err(|_| FORMAT)?, Layout::Contiguous {..}) || !dataset.filters().is_empty()
        {
            return Err(FORMAT);
        }
        let [x,y,z] = shape.map(|n| n as u64);
        let data = complex_values(&dataset, &[3,x,y,z], Precision::Single)?;
        Ok(Self {monitor, source, shape, frequency_hz, primary_mm, component_axis_mm, data})
    }

    pub(crate) fn describe(&self) -> Value
    {
        let (id,label,prefix,unit,basis) = self.monitor.description();
        let components: Vec<_> = AXES.iter().enumerate().map(|(index, axis)| {
            let coordinates: [Vec<f64>; 3] = std::array::from_fn(|other| self.coordinates(other,index).to_vec());
            json!({"component":axis,"label":format!("{prefix}{axis}"),"coordinates_mm":axes_object(&coordinates),"shape":self.shape})
        }).collect();
        json!({"monitor_id":id,"label":label,"unit":unit,"normalization":"pulse_fourier_spectrum_native_2dt",
            "frequency_hz":[self.frequency_hz],"components":components,"source_ref":self.source,"coordinate_basis":basis,
            "phase_correction":"none_raw_time_location"})
    }

    /// @brief 실제 격자에서 지정한 단면·성분의 복소 표본을 다시 계산 없이 반환한다.
    pub(crate) fn page(&self, request: &FieldPage, selection: &Value) -> Result<Value>
    {
        let section = request.section(self.shape,1)?;
        let coordinates = std::array::from_fn(|axis| self.coordinates(axis,section.component));
        let mut payload = section.present(selection,coordinates,|component,pos| {
            let [nx,ny,nz] = self.shape;
            Ok(self.data[((component*nx+pos[0])*ny+pos[1])*nz+pos[2]])
        })?;
        let (_,_,_,unit,basis) = self.monitor.description();
        payload["unit"] = json!(unit);
        payload["normalization"] = json!("pulse_fourier_spectrum_native_2dt");
        payload["frequency_hz"] = json!(self.frequency_hz);
        payload["source_ref"] = self.source.clone();
        payload["coordinate_basis"] = json!(basis);
        Ok(payload)
    }

    fn coordinates(&self, axis: usize, component: usize) -> &[f64]
    {
        if axis == component {&self.component_axis_mm[axis]} else {&self.primary_mm[axis]}
    }
}

impl FieldPage
{
    /// @brief 실제 주파수와 격자 범위에 맞는 4096표본 이하의 직교 단면을 고른다.
    pub(crate) fn section(&self, shape: [usize;3], frequencies: usize) -> Result<FieldSection>
    {
        let normal = axis_index(self.plane.normal_axis)?;
        let component = axis_index(self.component)?;
        let [normal_index,stride] = [self.plane.index,self.stride];
        if normal_index >= shape[normal] || self.frequency_index >= frequencies || !(1..=100_000).contains(&stride)
        {
            return Err(Error::Schema("필드 단면·주파수·stride 인덱스가 기록 범위를 벗어났습니다."));
        }
        let axes: Vec<_> = (0..3).filter(|axis| *axis != normal).collect();
        let u = roi(self.roi.u_start,self.roi.u_count,shape[axes[0]],stride)?;
        let v = roi(self.roi.v_start,self.roi.v_count,shape[axes[1]],stride)?;
        if u.len()*v.len() > MAX_FIELD_POINTS
        {
            return Err(Error::Resource("필드 한 응답의 최대 4096표본을 초과했습니다."));
        }
        Ok(FieldSection {normal,normal_index,component,axes:[axes[0],axes[1]],u,v})
    }

    pub(crate) fn frequency_index(&self) -> usize
    {
        self.frequency_index
    }
}

/// @brief 검증된 실제 표본만 읽어 원본 값과 공통 단면 표시를 연결한다.
pub(crate) struct FieldSection
{
    normal: usize,
    normal_index: usize,
    component: usize,
    axes: [usize;2],
    u: Vec<usize>,
    v: Vec<usize>,
}

impl FieldSection
{
    pub(crate) fn present(&self, selection: &Value, coordinates: [&[f64];3],
        mut read: impl FnMut(usize,[usize;3]) -> Result<Complex>) -> Result<Value>
    {
        let mut values = Vec::with_capacity(self.v.len());
        let mut magnitudes = Vec::with_capacity(self.v.len());
        let mut phases = Vec::with_capacity(self.v.len());
        let mut states = Vec::with_capacity(self.v.len());
        let mut peak = 0_f64;
        for &v_index in &self.v
        {
            let mut samples = Vec::with_capacity(self.u.len());
            let mut magnitude = Vec::with_capacity(self.u.len());
            let mut phase = Vec::with_capacity(self.u.len());
            let mut state = Vec::with_capacity(self.u.len());
            for &u_index in &self.u
            {
                let mut position = [self.normal_index;3];
                position[self.axes[0]] = u_index;
                position[self.axes[1]] = v_index;
                let [real,imag] = read(self.component,position)?;
                if !real.is_finite() || !imag.is_finite()
                {
                    samples.push(None);
                    magnitude.push(None);
                    phase.push(None);
                    state.push("nonfinite");
                    continue;
                }
                let size = real.hypot(imag);
                peak = peak.max(size);
                samples.push(Some([real,imag]));
                magnitude.push(Some(size));
                phase.push((size > 0.).then(|| imag.atan2(real).to_degrees()));
                state.push(if size > 0. {"valid"} else {"zero_magnitude_phase_undefined"});
            }
            values.push(samples);
            magnitudes.push(magnitude);
            phases.push(phase);
            states.push(state);
        }
        let locations = |axis: usize, indices: &[usize]| indices.iter().map(|index| coordinates[axis][*index]).collect::<Vec<_>>();
        Ok(json!({"selection":selection,"u_axis":AXES[self.axes[0]],"v_axis":AXES[self.axes[1]],
            "normal_position_mm":coordinates[self.normal][self.normal_index],
            "u_indices":self.u,"v_indices":self.v,"u_coordinates_mm":locations(self.axes[0],&self.u),
            "v_coordinates_mm":locations(self.axes[1],&self.v),"values_ri":values,"magnitude":magnitudes,
            "phase_deg":phases,"state":states,"color":magnitudes,"color_range":[0.,peak],
            "color_scope":"returned_page_magnitude","phase_correction":"none_raw_time_location","interpolation":"none"}))
    }
}

fn axes_object(axes: &[Vec<f64>; 3]) -> Value
{
    json!({"x":axes[0],"y":axes[1],"z":axes[2]})
}

fn axis_index(axis: char) -> Result<usize>
{
    AXES.iter().position(|value| *value == axis).ok_or(Error::Schema("필드 단면과 성분 축은 x·y·z 중 하나여야 합니다."))
}

fn roi(start: usize, count: usize, size: usize, stride: usize) -> Result<Vec<usize>>
{
    let end = start.checked_add(count).filter(|end| count > 0 && *end <= size)
        .ok_or(Error::Schema("필드 ROI가 실제 기록 격자를 벗어났습니다."))?;
    Ok((start..end).step_by(stride).collect())
}

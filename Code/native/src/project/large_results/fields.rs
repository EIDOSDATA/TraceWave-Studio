//! @brief 외부 openEMS 복소 필드의 실제 좌표와 필요한 단면 표본만 읽는다.

use super::hdf::{Hdf,Part,children,integrity};
use super::MAX_FIELD_BYTES;
use crate::solver::{FieldPage,hdf::{Precision,complex_width}};
use crate::{Error,Result};
use hdf5_pure::{AttrValue,make_f64_type};
use serde_json::{Value,json};
use std::collections::HashMap;

const AXES: [&str;3] = ["x","y","z"];
const PROFILE: &str = "rfad.result-field/0.1";
const MAX_AXIS_POINTS: usize = 4096;
const WARNINGS: [&str;2] = [
    "외부 결과 원문입니다. 설계/해석 실행, 제작·측정 및 독립 물리 검증이 확립되지 않았습니다.",
    "기록한 격자 좌표와 복소값을 표시합니다. Yee 성분 위치나 절대 단위를 추정하지 않습니다.",
];

pub(super) struct Field
{
    frequencies: Vec<f64>,
    shape: [usize;3],
    coordinates: [Vec<f64>;3],
    arrays: Vec<Part>,
    prefix: &'static str,
}

impl Field
{
    /// @brief 메타데이터의 원래 NXYZ·primary 좌표·주파수와 복소 배열을 대조한다.
    pub fn read(hdf: &Hdf) -> Result<Self>
    {
        let root = hdf.file.root();
        children(&root,&["Mesh","FieldData"],&[])?;
        let attributes = root.attrs().map_err(integrity)?;
        let dump = integer(&attributes,"dump_type")?;
        let prefix = match dump
        {
            0 => "E",
            2 => "J",
            3 => "rotH",
            _ => return Err(Error::Unsupported("외부 필드는 E, J, rotH 원문을 지원합니다.")),
        };
        attrs(&attributes,&["openEMS_HDF5_version","dual_mesh","dump_type"],&["legacy_fmt"])?;
        if scalar(&attributes,"openEMS_HDF5_version")? != 0.3 || integer(&attributes,"dual_mesh")? != 0
            || (attributes.contains_key("legacy_fmt") && integer(&attributes,"legacy_fmt")? != 0)
        {
            return Err(Error::Version("외부 결과는 openEMS 0.3 기본 복소 필드 형식이어야 합니다."));
        }
        let mesh = root.group("Mesh").map_err(integrity)?;
        children(&mesh,&[],&AXES)?;
        let attributes = mesh.attrs().map_err(integrity)?;
        attrs(&attributes,&["mesh_scaling","mesh_type"],&[])?;
        if scalar(&attributes,"mesh_scaling")? != 0.001 || integer(&attributes,"mesh_type")? != 0
        {
            return Err(Error::Unsupported("외부 결과의 직교 격자와 mm 원래 길이 단위가 다릅니다."));
        }
        let mut coordinates = std::array::from_fn(|_| Vec::new());
        let mut shape = [0;3];
        let mut occupied = Vec::new();
        for (index,axis) in AXES.into_iter().enumerate()
        {
            let dataset = mesh.dataset(axis).map_err(integrity)?;
            let length = dataset.shape().map_err(integrity)?;
            let [length @ 1..=4096] = length.as_slice() else
            {
                return Err(Error::Resource("외부 필드 좌표는 축 합계 최대 4096개입니다."));
            };
            shape[index] = *length as usize;
            if shape.iter().sum::<usize>() > MAX_AXIS_POINTS || dataset.datatype().map_err(integrity)? != make_f64_type()
            {
                return Err(Error::Resource("외부 필드 좌표는 float64이며 합계 최대 4096개입니다."));
            }
            attrs(&dataset.attrs().map_err(integrity)?,&[],&[])?;
            let region = hdf.part(&dataset,&[*length],&make_f64_type(),&mut occupied)?;
            let axis = hdf.f64s(region,0..*length)?;
            if axis.iter().any(|value| !value.is_finite() || !(*value*1000.).is_finite()) || axis.windows(2).any(|v| v[0] >= v[1])
            {
                return Err(Error::Integrity("외부 필드의 실제 원래 좌표는 유한 증가 축이어야 합니다."));
            }
            coordinates[index] = axis.into_iter().map(|value| value*1000.).collect();
        }
        let fields = root.group("FieldData").map_err(integrity)?;
        attrs(&fields.attrs().map_err(integrity)?,&[],&[])?;
        children(&fields,&["FD"],&[])?;
        let fd = fields.group("FD").map_err(integrity)?;
        let attributes = fd.attrs().map_err(integrity)?;
        attrs(&attributes,&["frequency"],&[])?;
        let frequencies = match attributes.get("frequency")
        {
            Some(AttrValue::F64Array(values)) => values.clone(),
            Some(AttrValue::F32Array(values)) => values.iter().copied().map(f64::from).collect(),
            Some(value) => value.to_i64s().map(|values| values.into_iter().map(|value| value as f64).collect())
                .ok_or(Error::Unsupported("외부 필드 주파수 배열의 자료형이 다릅니다."))?,
            None => return Err(Error::Unsupported("외부 필드 주파수가 없습니다.")),
        };
        if !(1..=3).contains(&frequencies.len())
        {
            return Err(Error::Resource("외부 필드는 1~3개 기록 주파수를 지원합니다."));
        }
        if frequencies.iter().any(|value| !value.is_finite() || *value <= 0.) || frequencies.windows(2).any(|v| v[0] >= v[1])
        {
            return Err(Error::Unsupported("외부 필드 주파수는 유한 양수이며 증가해야 합니다."));
        }
        let names = ["f0","f1","f2"];
        children(&fd,&[],&names[..frequencies.len()])?;
        if (shape.iter().product::<usize>() as u64) * 24 * frequencies.len() as u64 > MAX_FIELD_BYTES
        {
            return Err(Error::Resource("외부 필드의 배열이 원래 주파수와 용량 상한을 초과합니다."));
        }
        let mut arrays = Vec::new();
        let dimensions = [3,shape[0] as u64,shape[1] as u64,shape[2] as u64];
        for (index,frequency) in frequencies.iter().enumerate()
        {
            let array = fd.dataset(names[index]).map_err(integrity)?;
            let attributes = array.attrs().map_err(integrity)?;
            attrs(&attributes,&["d_order","frequency"],&[])?;
            if scalar(&attributes,"frequency")? != *frequency
                || attributes["d_order"].as_str() != Some("NXYZ") || array.shape().map_err(integrity)? != dimensions
            {
                return Err(Error::Integrity("외부 복소64 필드의 NXYZ 배열과 실제 주파수가 다릅니다."));
            }
            let width = complex_width(&array,&Precision::Single)?;
            arrays.push(hdf.typed_part(&array,&dimensions,u64::from(width),&mut occupied)?);
        }
        Ok(Self {frequencies,shape,coordinates,arrays,prefix})
    }

    pub fn summary(&self) -> Value
    {
        json!({"frequency_hz":self.frequencies,"shape":self.shape})
    }

    pub fn describe(&self, reference: &Value) -> Value
    {
        let [x,y,z] = &self.coordinates;
        let coordinates = json!({"x":x,"y":y,"z":z});
        let components: Vec<_> = AXES.into_iter().map(|axis| json!({"component":axis,"label":format!("{}{axis}",self.prefix),
            "shape":self.shape,"coordinates_mm":coordinates})).collect();
        json!({"profile":PROFILE,"warnings":WARNINGS,"physics_validated":false,"status":"available","monitors":[{
            "monitor_id":"external","label":format!("{} (외부 원문)",self.prefix),"unit":"미정",
            "frequency_hz":self.frequencies,"source_ref":reference,"components":components}]})
    }

    /// @brief 반환하는 단면의 실제 복소 원문 표본만 요청한 봉인 블록으로 읽는다.
    pub fn page(&self, hdf: &Hdf, reference: &Value, body: &Value) -> Result<Value>
    {
        let request: FieldPage = serde_json::from_value(body.clone())
            .map_err(|_| Error::Schema("외부 필드 단면의 원래 범위와 성분을 지정하십시오."))?;
        if request.monitor_id != "external"
        {
            return Err(Error::Schema("선택한 외부 필드 모니터가 없습니다."));
        }
        let section = request.section(self.shape,self.frequencies.len())?;
        let region = self.arrays[request.frequency_index()];
        let [nx,ny,nz] = self.shape;
        let mut page = section.present(body,std::array::from_fn(|axis| self.coordinates[axis].as_slice()),
            |component,[x,y,z]| {
                let value = 8*((((component*nx+x)*ny+y)*nz+z) as u64);
                let raw = hdf.range(region,value..value+8)?;
                let read = |bytes: &[u8]| f64::from(f32::from_le_bytes(bytes.try_into().expect("복소64 성분은 4바이트입니다.")));
                Ok([read(&raw[..4]),read(&raw[4..])])
            })?;
        page["profile"] = json!(PROFILE);
        page["warnings"] = json!(WARNINGS);
        page["physics_validated"] = json!(false);
        page["unit"] = json!("미정");
        page["normalization"] = Value::Null;
        page["frequency_hz"] = json!(self.frequencies[request.frequency_index()]);
        page["source_ref"] = reference.clone();
        page["coordinate_basis"] = json!("recorded_primary_coordinates");
        Ok(page)
    }
}

fn attrs(attributes: &HashMap<String,AttrValue>, required: &[&str], optional: &[&str]) -> Result<()>
{
    if !required.iter().all(|key| attributes.contains_key(*key))
        || !attributes.keys().all(|key| required.contains(&key.as_str()) || optional.contains(&key.as_str()))
    {
        return Err(Error::Unsupported("외부 필드의 필수 속성과 지원 형식이 다릅니다."));
    }
    Ok(())
}

fn integer(attributes: &HashMap<String,AttrValue>, key: &str) -> Result<i64>
{
    let value = attributes.get(key).ok_or(Error::Unsupported("외부 필드의 원래 숫자 속성이 없습니다."))?;
    match value
    {
        AttrValue::I8(_) | AttrValue::I16(_) | AttrValue::I32(_) | AttrValue::I64(_)
        | AttrValue::U8(_) | AttrValue::U16(_) | AttrValue::U32(_) | AttrValue::U64(_) => value.as_i64()
            .ok_or(Error::Unsupported("외부 필드 속성의 정수 범위가 다릅니다.")),
        _ => Err(Error::Unsupported("외부 필드의 원래 숫자 자료형이 다릅니다.")),
    }
}

fn scalar(attributes: &HashMap<String,AttrValue>, key: &str) -> Result<f64>
{
    let value = match attributes.get(key)
    {
        Some(AttrValue::F32(value)) => f64::from(*value),
        Some(AttrValue::F64(value)) => *value,
        _ => integer(attributes,key)? as f64,
    };
    if !value.is_finite()
    {
        return Err(Error::Integrity("외부 필드의 원래 숫자 속성이 유한하지 않습니다."));
    }
    Ok(value)
}

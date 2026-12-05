//! @brief 외부 복소 곡선의 주파수, 원래 표본과 결측 상태를 읽는다.

use super::{exact, hdf::{Hdf,Part,children,integrity}, name};
use crate::{Error, Result, canonical_bytes};
use hdf5_pure::{Dataset,make_f64_type,make_u8_type};
use serde_json::{Value,json};
use std::ops::Range;

const PROFILE: &str = "rfad.large-complex-traces/0.1";
const MAX_TRACES: usize = 8;
const MAX_SAMPLES: u64 = 100_000;
const READ_ROWS: u64 = 4096;
const EXACT_ROWS: u64 = 101;
const MAX_BUCKETS: u64 = 64;

pub(super) struct Traces
{
    declaration: Value,
    curves: Vec<Curve>,
}

struct Curve
{
    frequencies: Part,
    values: Part,
    valid: Part,
    count: u64,
}

struct Samples
{
    axis: Vec<f64>,
    values: Vec<f64>,
    valid: Vec<u8>,
}

impl Traces
{
    /// @brief 유한 배열 헤더와 명시한 S/Z/Y·단위를 확인하고 등록할 때 전 표본을 검증한다.
    pub fn read(hdf: &Hdf, verify_samples: bool) -> Result<Self>
    {
        let root = hdf.file.root();
        children(&root,&["traces"],&["metadata_json"])?;
        if !root.attr_datatypes().map_err(integrity)?.is_empty()
        {
            return Err(Error::Unsupported("복소 곡선 루트에는 등록용 속성이 없어야 합니다."));
        }
        let metadata_dataset = root.dataset("metadata_json").map_err(integrity)?;
        without_attrs(&metadata_dataset)?;
        let metadata_shape = metadata_dataset.shape().map_err(integrity)?;
        let [size @ 1..=16384] = metadata_shape.as_slice() else
        {
            return Err(Error::Resource("복소 곡선의 메타데이터는 최대 16 KiB입니다."));
        };
        let mut occupied = Vec::new();
        let metadata = hdf.part(&metadata_dataset,&[*size],&make_u8_type(),&mut occupied)?;
        let raw = hdf.range(metadata,0..*size)?;
        let declaration = crate::protocol::unique_json(&raw).map_err(integrity)?;
        if !exact(&declaration,&["profile","quantity","unit","curves"])
        {
            return Err(Error::Schema("복소 곡선의 메타데이터 필드가 다릅니다."));
        }
        let unit = match declaration["quantity"].as_str()
        {
            Some("S") => json!("1"),
            Some("Z") => json!("ohm"),
            Some("Y") => json!("S"),
            None if declaration["quantity"].is_null() => Value::Null,
            _ => return Err(Error::Version("복소 곡선의 물리량 선언이 다릅니다.")),
        };
        if declaration["profile"] != PROFILE
        {
            return Err(Error::Version("복소 곡선 HDF5의 프로필이 다릅니다."));
        }
        if declaration["unit"] != unit
        {
            return Err(Error::Unit("복소 곡선의 물리량과 단위 선언이 다릅니다."));
        }
        let entries = declaration["curves"].as_array().filter(|entries| (1..=MAX_TRACES).contains(&entries.len()))
            .ok_or(Error::Schema("복소 곡선은 최대 여덟 개의 메타데이터를 지원합니다."))?;
        if canonical_bytes(&declaration)? != raw
        {
            return Err(Error::Schema("복소 곡선의 원본 메타데이터는 정규 JSON이어야 합니다."));
        }
        let group = root.group("traces").map_err(integrity)?;
        let names: Vec<_> = (0..entries.len()).map(|index| format!("t{index}")).collect();
        children(&group,&names.iter().map(String::as_str).collect::<Vec<_>>(),&[])?;
        if !group.attr_datatypes().map_err(integrity)?.is_empty()
        {
            return Err(Error::Schema("복소 곡선의 원본 목록에는 별도 속성이 없어야 합니다."));
        }
        let mut curves = Vec::new();
        for (entry,name) in entries.iter().zip(names)
        {
            validate(entry)?;
            let curve = group.group(&name).map_err(integrity)?;
            children(&curve,&[],&["frequency_hz","values_ri","valid"])?;
            if !curve.attr_datatypes().map_err(integrity)?.is_empty()
            {
                return Err(Error::Schema("복소 곡선의 표본 그룹에 추가 속성이 있습니다."));
            }
            let frequencies = curve.dataset("frequency_hz").map_err(integrity)?;
            let values = curve.dataset("values_ri").map_err(integrity)?;
            let valid = curve.dataset("valid").map_err(integrity)?;
            for array in [&frequencies,&values,&valid]
            {
                without_attrs(array)?;
            }
            let shape = frequencies.shape().map_err(integrity)?;
            let [count @ 1..=MAX_SAMPLES] = shape.as_slice() else
            {
                return Err(Error::Resource("복소 곡선당 주파수는 최대 100,000개입니다."));
            };
            let registered = Curve {
                frequencies:hdf.part(&frequencies,&[*count],&make_f64_type(),&mut occupied)?,
                values:hdf.part(&values,&[*count,2],&make_f64_type(),&mut occupied)?,
                valid:hdf.part(&valid,&[*count],&make_u8_type(),&mut occupied)?,
                count:*count,
            };
            if verify_samples
            {
                registered.verify(hdf)?;
            }
            curves.push(registered);
        }
        Ok(Self {declaration,curves})
    }

    pub fn describe(&self) -> Value
    {
        let mut rows = self.declaration["curves"].clone();
        if let Some(entries) = rows.as_array_mut()
        {
            for (row,curve) in entries.iter_mut().zip(&self.curves)
            {
                row["count"] = json!(curve.count);
            }
        }
        json!({"curves":rows,"quantity":self.declaration["quantity"],"unit":self.declaration["unit"]})
    }

    /// @brief 각 곡선의 원래 표본 또는 64개 이내 구간별 유효 최솟값·최댓값을 반환한다.
    pub fn page(&self, hdf: &Hdf, request: &Value) -> Result<Value>
    {
        let mode = request["mode"].as_str().filter(|mode| matches!(*mode,"exact" | "overview"))
            .ok_or(Error::Schema("복소 곡선의 조회 방식이 다릅니다."))?;
        let offset = request["offset"].as_u64().filter(|offset| *offset < MAX_SAMPLES && (mode == "exact" || *offset == 0))
            .ok_or(Error::Schema("복소 곡선의 조회 시작 위치가 다릅니다."))?;
        let component = match request["metric"].as_str()
        {
            Some("real") => 0,
            Some("imag") => 1,
            _ => return Err(Error::Schema("복소 곡선의 표시 항목이 다릅니다.")),
        };
        let mut pages = Vec::new();
        let mut counts = Vec::new();
        let parameter = self.declaration["quantity"].as_str().unwrap_or("unspecified");
        for curve in &self.curves
        {
            counts.push(curve.count);
            let mut samples = Vec::new();
            if mode == "exact" && offset < curve.count
            {
                let data = curve.read(hdf,offset..(offset+EXACT_ROWS).min(curve.count))?;
                samples.extend((0..data.axis.len()).map(|index| data.sample(index,offset)));
            }
            if mode == "overview"
            {
                let width = curve.count.div_ceil(MAX_BUCKETS);
                for start in (0..curve.count).step_by(width as usize)
                {
                    let data = curve.read(hdf,start..(start+width).min(curve.count))?;
                    samples.extend(data.extrema(component).into_iter().map(|index| data.sample(index,start)));
                }
            }
            pages.push(json!({"samples":samples,"parameter_kind":parameter}));
        }
        let next = (mode == "exact" && counts.iter().any(|count| offset + EXACT_ROWS < *count)).then_some(offset+EXACT_ROWS);
        Ok(json!({"pages":pages,"counts":counts,"offset":offset,"mode":mode,"metric":request["metric"],"next_offset":next}))
    }
}

impl Curve
{
    fn read(&self, hdf: &Hdf, range: Range<u64>) -> Result<Samples>
    {
        Ok(Samples {axis:hdf.f64s(self.frequencies,range.clone())?,
            values:hdf.f64s(self.values,2*range.start..2*range.end)?,valid:hdf.range(self.valid,range)?})
    }

    fn verify(&self, hdf: &Hdf) -> Result<()>
    {
        let mut last = 0.0;
        for start in (0..self.count).step_by(READ_ROWS as usize)
        {
            let samples = self.read(hdf,start..(start+READ_ROWS).min(self.count))?;
            for (index,frequency) in samples.axis.iter().enumerate()
            {
                let valid = samples.valid[index];
                if !frequency.is_finite() || *frequency <= last || valid > 1 || (valid == 1
                    && samples.values[2*index..2*index+2].iter().any(|value| !value.is_finite() || value.abs() > 1e100))
                {
                    return Err(Error::Schema("주파수와 유효 복소 표본 및 마스크를 확인하십시오."));
                }
                last = *frequency;
            }
        }
        Ok(())
    }
}

impl Samples
{
    fn sample(&self, index: usize, offset: u64) -> Value
    {
        let valid = self.valid[index] == 1;
        json!({"index":offset+index as u64,"frequency_hz":self.axis[index],"real":valid.then_some(self.values[2*index]),
            "imag":valid.then_some(self.values[2*index+1]),"valid":valid})
    }

    fn extrema(&self, component: usize) -> Vec<usize>
    {
        let mut found: Option<(usize,usize)> = None;
        let number = |index| self.values[2*index+component];
        for (index,valid) in self.valid.iter().enumerate()
        {
            if *valid == 0
            {
                continue;
            }
            found = match found
            {
                None => Some((index,index)),
                Some((lower,upper)) => Some((if number(index)<number(lower) {index} else {lower},
                    if number(index)>number(upper) {index} else {upper})),
            };
        }
        let Some((lower,upper)) = found else {return Vec::new();};
        if lower == upper
        {
            vec![lower]
        }
        else
        {
            vec![lower.min(upper),lower.max(upper)]
        }
    }
}

fn without_attrs(dataset: &Dataset) -> Result<()>
{
    if !dataset.attr_datatypes().map_err(integrity)?.is_empty()
    {
        return Err(Error::Unsupported("외부 곡선은 속성 없는 고정 데이터셋만 지원합니다."));
    }
    Ok(())
}

fn validate(entry: &Value) -> Result<()>
{
    if !exact(entry,&["label","source","reference_ohm","measurement"])
    {
        return Err(Error::Schema("복소 곡선의 이름 또는 출처 구조가 다릅니다."));
    }
    name(&entry["label"])?;
    for field in ["source","measurement"]
    {
        if !entry[field].is_null()
        {
            name(&entry[field])?;
        }
    }
    if !entry["reference_ohm"].is_null() && entry["reference_ohm"].as_f64().is_none_or(|value| !value.is_finite() || value <= 0.0)
    {
        return Err(Error::Schema("기준 임피던스는 양수 또는 미정이어야 합니다."));
    }
    Ok(())
}

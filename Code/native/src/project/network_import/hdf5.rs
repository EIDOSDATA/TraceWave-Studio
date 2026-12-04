//! @brief 정규 RF HDF5 파일의 저장 구조와 원문 수치, 조건을 대조한다.

use super::{Candidate, DECLARABLE, Problem, hdf5_links, validate_conditions, validate_declaration};
use super::hdf5_links::REQUIRED_DATASETS;
use crate::canonical::canonical_bytes;
use crate::project::network_page::{Hdf5Array, NetworkPage, hdf5_profile};
use hdf5_pure::{CharacterSet, Dataset, Datatype, DatatypeByteOrder, File, FixedPointLayout, FloatingPointLayout, Layout, StringPadding};
use serde_json::Value;
use std::{collections::{BTreeMap, BTreeSet}, ops::Range};
use uuid::Uuid;

const DATASETS: [&str; 10] = ["profile", "metadata_json", "frequency_hz", "network_value_present",
    "valid_mask", "sample_status", "sample_origin", "z0_ohm", "z0_value_present", "port_ids"];
const FIELDS: [&str; 19] = ["schema", "parameter_kind", "unit", "frequency_hz", "port_ids", "port_names",
    "values_ri", "valid_mask", "sample_status", "z0_ohm", "wave_definition", "phasor_convention",
    "reference_planes", "port_modes", "current_orientation", "sample_origin", "provenance", "conditions", "source_refs"];

/// @brief 원문 바이트 안에서 확인된 배열로 복소 자료와 출처를 복원한다.
pub(super) fn parse(raw: &[u8]) -> Candidate<Value>
{
    if !raw.starts_with(b"\x89HDF\r\n\x1a\n")
    {
        return Err(Problem::new("E_SCHEMA", "현재 profile의 HDF5 서명이 아닙니다.", "network"));
    }
    let file = File::from_bytes(raw.to_vec()).map_err(|_| structure("network"))?;
    let root = file.root();
    if hdf5_links::root_count(raw, file.superblock()) != Some(REQUIRED_DATASETS)
        || !root.attr_datatypes().map_err(|_| structure("network"))?.is_empty()
    {
        return Err(unsupported("현재 HDF5 profile은 속성 없는 11개 dataset만 허용합니다.", "network"));
    }
    let opened = root.iter_datasets().map_err(|_| structure("network"))?.collect::<BTreeMap<_, _>>();
    if opened.len() != REQUIRED_DATASETS || DATASETS.iter().any(|name| !opened.contains_key(*name))
        || ["s", "z", "y"].iter().filter(|name| opened.contains_key(**name)).count() != 1
    {
        return Err(unsupported("HDF5에는 속성 없는 직접 dataset만 허용합니다.", "network"));
    }
    let mut ranges = Vec::with_capacity(opened.len());
    for (name, dataset) in &opened
    {
        let name = field(name);
        let span = data_range(raw, dataset, name)?;
        if ranges.iter().any(|other: &Range<usize>| span.start < other.end && other.start < span.end)
        {
            return Err(unsupported("HDF5 dataset의 hard-link 별칭 또는 겹치는 저장소는 지원하지 않습니다.", name));
        }
        ranges.push(span);
    }
    let profile = hdf5_profile().map_err(|_| structure("profile"))?;
    let descriptor = &opened["profile"];
    check_type(descriptor, unsigned_byte(), "profile")?;
    check_shape(descriptor, &[profile.len() as u64], "profile")?;
    if file_bytes(raw, descriptor, profile.len(), "profile")? != profile
    {
        return Err(Problem::new("E_VERSION", "알 수 없는 HDF5 profile 또는 레이아웃 버전입니다.", "profile"));
    }
    let metadata = &opened["metadata_json"];
    check_type(metadata, unsigned_byte(), "metadata_json")?;
    let shape = metadata.shape().map_err(|_| structure("metadata_json"))?;
    let [length @ 1..=4_194_304] = shape.as_slice() else
    {
        return Err(Problem::new("E_RESOURCE", "HDF5 metadata 배열 상한을 벗어났습니다.", "metadata_json"));
    };
    let metadata = file_bytes(raw, metadata, *length as usize, "metadata_json")?;
    let data = crate::protocol::unique_json(metadata).map_err(|_| structure("metadata_json"))?;
    let table = validate_metadata(&data)?;
    if canonical_bytes(&data).map_err(|_| structure("metadata_json"))? != metadata
    {
        return Err(Problem::new("E_HASH", "HDF5 metadata JSON이 canonical 원본과 다릅니다.", "metadata_json"));
    }
    let arrays = table.hdf5_arrays(profile, metadata.to_vec()).map_err(|_| structure("metadata_json"))?;
    for (name, shape, values) in arrays
    {
        let dataset = opened.get(name).ok_or_else(|| Problem::new("E_HASH", "HDF5 행렬 종류와 metadata가 다릅니다.", "network"))?;
        check_shape(dataset, &shape, name)?;
        if !equal_array(raw, dataset, values, name)?
        {
            return Err(Problem::new("E_HASH", "HDF5 정규화 배열이 metadata 또는 유효 mask와 다릅니다.", name));
        }
    }
    Ok(data)
}

fn validate_metadata(data: &Value) -> Candidate<NetworkPage>
{
    if data.as_object().is_none_or(|fields| fields.len() != FIELDS.len() || FIELDS.iter().any(|key| !fields.contains_key(*key)))
        || data["schema"] != "rfad.network-data/0.1"
    {
        return Err(Problem::new("E_SCHEMA", "네트워크 필드 또는 schema가 다릅니다.", "network"));
    }
    let count = data["port_ids"].as_array().filter(|ids| (1..=12).contains(&ids.len()))
        .ok_or_else(|| Problem::new("E_RESOURCE", "현재 네트워크는 1~12포트를 지원합니다.", "port_ids"))?.len();
    if data["frequency_hz"].as_array().is_none_or(|axis| !(1..=1001).contains(&axis.len()))
    {
        return Err(Problem::new("E_RESOURCE", "표본은 1~1001개여야 합니다.", "frequency_hz"));
    }
    if !matches!((data["parameter_kind"].as_str(), data["unit"].as_str()),
        (Some("S"), Some("1")) | (Some("Z"), Some("ohm")) | (Some("Y"), Some("S")))
    {
        return Err(Problem::new("E_UNIT", "S/Z/Y 종류와 단위가 일치해야 합니다.", "parameter_kind"));
    }
    let ids = data["port_ids"].as_array().expect("검사한 포트 축이 필요합니다.");
    if ids.iter().any(|value| value.as_str().is_none_or(|text| Uuid::parse_str(text).map_or(true, |id| id.to_string() != text)))
    {
        return Err(Problem::new("E_SCHEMA", "정규 포트 UUID가 필요합니다.", "port_ids"));
    }
    if ids.iter().filter_map(Value::as_str).collect::<BTreeSet<_>>().len() != count
    {
        return Err(Problem::new("E_CONFLICT", "포트 ID가 중복됩니다.", "port_ids"));
    }
    for &key in DECLARABLE
    {
        validate_declaration(key, &data[key], count)?;
    }
    if !data["provenance"].is_object()
    {
        return Err(Problem::new("E_SCHEMA", "출처는 object여야 합니다.", "provenance"));
    }
    validate_conditions(&data["provenance"], 0)?;
    if canonical_bytes(&data["provenance"]).map_or(true, |bytes| bytes.len() > 64 * 1024)
    {
        return Err(Problem::new("E_RESOURCE", "출처/조건 사본 64 KiB 상한을 초과했습니다.", "provenance"));
    }
    if data["sample_origin"].as_array().is_none_or(|origins| origins.iter().any(|origin|
        !matches!(origin.as_str(), Some("computed" | "measured" | "imported" | "derived" | "interpolated" | "unknown"))))
    {
        return Err(Problem::new("E_SCHEMA", "표본별 계산/측정/보간 출처가 필요합니다.", "sample_origin"));
    }
    NetworkPage::decode(data).map_err(|_| Problem::new("E_SCHEMA", "복소 표본과 축, 유효 mask를 확인할 수 없습니다.", "network"))
}

/// @brief 외부 접근 없이 검사된 연속 저장 범위만 원문에서 참조한다.
fn data_range(raw: &[u8], dataset: &Dataset, name: &'static str) -> Candidate<Range<usize>>
{
    if !dataset.attr_datatypes().map_err(|_| structure(name))?.is_empty()
    {
        return Err(unsupported("HDF5에는 속성 없는 고정 dataset만 허용합니다.", name));
    }
    let Layout::Contiguous {address: Some(address), size} = dataset.layout().map_err(|_| structure(name))? else
    {
        return Err(unsupported("HDF5 chunk, VDS 또는 외부 저장소는 지원하지 않습니다.", name));
    };
    if !dataset.filter_pipeline().is_empty()
    {
        return Err(unsupported("HDF5 압축과 필터는 지원하지 않습니다.", name));
    }
    let end = address.checked_add(size).filter(|end| *end <= raw.len() as u64 && size > 0)
        .ok_or_else(|| structure(name))?;
    Ok(address as usize..end as usize)
}

fn file_bytes<'a>(raw: &'a [u8], dataset: &Dataset, size: usize, name: &'static str) -> Candidate<&'a [u8]>
{
    let range = data_range(raw, dataset, name)?;
    if range.len() != size
    {
        return Err(structure(name));
    }
    Ok(&raw[range])
}

fn check_shape(dataset: &Dataset, shape: &[u64], name: &'static str) -> Candidate<()>
{
    if dataset.shape().map_err(|_| structure(name))? != shape
    {
        return Err(Problem::new("E_RESOURCE", "HDF5 배열 모양이 선언된 축과 다릅니다.", name));
    }
    Ok(())
}

fn check_type(dataset: &Dataset, expected: Datatype, name: &'static str) -> Candidate<()>
{
    let actual = dataset.datatype().map_err(|_| structure(name))?;
    let matching_encoding = match (&actual, &expected)
    {
        (Datatype::String {size:36, charset:CharacterSet::Ascii, ..},
         Datatype::String {size:36, charset:CharacterSet::Ascii, ..}) => true,
        (Datatype::FixedPoint {size:1, layout:actual, ..}, Datatype::FixedPoint {size:1, layout:expected, ..}) => actual == expected,
        _ => actual == expected,
    };
    if !matching_encoding
    {
        return Err(unsupported("HDF5 자료형 또는 endian이 profile과 다릅니다.", name));
    }
    Ok(())
}

fn unsigned_byte() -> Datatype
{
    Datatype::FixedPoint {size:1, byte_order:DatatypeByteOrder::LittleEndian,
        layout:FixedPointLayout {signed:false, bit_offset:0, bit_precision:8}}
}

fn equal_array(raw: &[u8], dataset: &Dataset, values: Hdf5Array, field: &'static str) -> Candidate<bool>
{
    match values
    {
        Hdf5Array::Bytes(bytes) =>
        {
            check_type(dataset, unsigned_byte(), field)?;
            Ok(file_bytes(raw, dataset, bytes.len(), field)? == bytes)
        }
        Hdf5Array::Floats(values) =>
        {
            check_type(dataset, Datatype::FloatingPoint {size:8, byte_order:DatatypeByteOrder::LittleEndian,
                layout:FloatingPointLayout::IEEE754_BINARY64}, field)?;
            let content = file_bytes(raw, dataset, values.len() * 8, field)?;
            Ok(content.chunks_exact(8).zip(values).all(|(bytes, expected)| {
                let actual = f64::from_le_bytes(bytes.try_into().expect("8바이트 실수가 필요합니다."));
                actual == expected || (actual.is_nan() && expected.is_nan())
            }))
        }
        Hdf5Array::PortIds(ids) =>
        {
            check_type(dataset, Datatype::String {size:36, padding:StringPadding::NullPad, charset:CharacterSet::Ascii}, field)?;
            Ok(file_bytes(raw, dataset, ids.len() * 36, field)?.chunks_exact(36).zip(ids)
                .all(|(encoded, id)| encoded == id.as_bytes()))
        }
    }
}

fn field(name: &str) -> &'static str
{
    DATASETS.iter().copied().find(|value| *value == name).unwrap_or("network")
}

fn structure(field: &'static str) -> Problem
{
    Problem::new("E_SCHEMA", "HDF5 구조 또는 metadata를 읽지 못했습니다.", field)
}

fn unsupported(message: &'static str, field: &'static str) -> Problem
{
    Problem::new("E_UNSUPPORTED", message, field)
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 부재 값과 주파수별 복소 기준 임피던스를 보존하고 마스크 변경을 거절한다.
    #[test]
    fn hdf5_keeps_sparse_values_and_refuses_a_different_presence_mask()
    {
        let dataset = json!({"schema":"rfad.network-data/0.1","parameter_kind":"Z","unit":"ohm",
            "frequency_hz":[1,2],"port_ids":["00000000-0000-0000-0000-000000000017"],"port_names":["원문"],
            "values_ri":[[[[0.5,0.1]]],[[null]]],"valid_mask":[[[true]],[[false]]],
            "sample_status":[[["valid"]],[["missing"]]],"z0_ohm":[[[50.0,2.0]],[null]],
            "wave_definition":"pseudo","phasor_convention":"unknown","reference_planes":[null],"port_modes":["unknown"],
            "current_orientation":["unknown"],"sample_origin":["measured","interpolated"],
            "provenance":{"원문":"보존"},"conditions":null,"source_refs":[]});
        let table = NetworkPage::decode(&dataset).expect("시험 자료의 복소 축이 필요합니다.");
        let mut raw = table.encode_hdf5(&dataset, 512 * 1024).expect("시험 자료를 내보낼 수 있어야 합니다.");
        assert_eq!(parse(&raw).map_err(|error| error.issue("field_path")).unwrap(), dataset);

        let file = File::from_bytes(raw.clone()).expect("시험 자료를 다시 열 수 있어야 합니다.");
        let presence = file.dataset("network_value_present").expect("값 존재 배열이 필요합니다.");
        let range = data_range(&raw, &presence, "network_value_present").map_err(|error| error.issue("field_path")).unwrap();
        raw[range.start + 1] = 1;
        let issue = parse(&raw).err().expect("원문과 다른 유효 배열은 거절해야 합니다.");
        assert_eq!(issue.code, "E_HASH");
        assert_eq!(issue.field, "network_value_present");
    }
}

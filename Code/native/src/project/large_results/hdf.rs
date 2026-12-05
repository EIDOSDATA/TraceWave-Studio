//! @brief 봉인 블록으로만 외부 HDF5의 고정 자료형과 원래 부분 배열을 읽는다.

use super::source::IndexedSource;
use crate::{Error, Result};
use hdf5_pure::{Dataset, Datatype, File, Group, Layout, Source};
use std::collections::BTreeSet;
use std::ops::Range;

const SIGNATURE: &[u8;8] = b"\x89HDF\r\n\x1a\n";

pub(super) struct Hdf
{
    pub file: File,
    reader: IndexedSource,
}

#[derive(Clone,Copy)]
pub(super) struct Part
{
    offset: u64,
    pub bytes: u64,
}

impl Hdf
{
    /// @brief 원래 위치에 서명이 있고 사용자 블록이 없는 HDF5만 읽는다.
    pub fn open(reader: IndexedSource) -> Result<Self>
    {
        let mut signature = [0;8];
        reader.read_at(0,&mut signature).map_err(integrity)?;
        if &signature != SIGNATURE
        {
            return Err(Error::Unsupported("대용량 결과의 HDF5 파일 서명이 다릅니다."));
        }
        let file = File::from_source(reader.clone()).map_err(integrity)?;
        if file.superblock().base_address.get() != 0
        {
            return Err(Error::Unsupported("대용량 결과의 HDF5 user block을 지원하지 않습니다."));
        }
        super::links::audit(&reader,file.superblock())?;
        Ok(Self {file,reader})
    }

    /// @brief 요청한 연속 구간에 해당하는 바이트만 같은 봉인 핸들에서 읽는다.
    pub fn range(&self, part: Part, range: Range<u64>) -> Result<Vec<u8>>
    {
        if range.start > range.end || range.end > part.bytes
        {
            return Err(Error::Integrity("외부 데이터 배열의 구간이 원본을 벗어났습니다."));
        }
        let length = usize::try_from(range.end-range.start).map_err(|_| Error::Resource("외부 배열 구간이 읽기 상한을 초과합니다."))?;
        self.reader.read_exact_at(part.offset+range.start,length).map_err(integrity)
    }

    /// @brief 압축, 가상, 외부 저장의 배열을 제외하고 서로 겹치지 않는 실제 파일 구간을 확인한다.
    pub fn part(&self, dataset: &Dataset, shape: &[u64], data_type: &Datatype, occupied: &mut Vec<Range<u64>>) -> Result<Part>
    {
        let dimensions = dataset.shape().map_err(integrity)?;
        if dimensions != shape
        {
            return Err(Error::Resource("외부 HDF5 배열의 크기가 선언한 축과 다릅니다."));
        }
        let actual = dataset.datatype().map_err(integrity)?;
        if actual != *data_type
        {
            return Err(Error::Unsupported("외부 HDF5의 자료형 또는 endian이 지원 계약과 다릅니다."));
        }
        self.typed_part(dataset,shape,actual.type_size() as u64,occupied)
    }

    pub fn typed_part(&self,dataset: &Dataset,shape: &[u64],element: u64,occupied: &mut Vec<Range<u64>>) -> Result<Part>
    {
        let Layout::Contiguous {address:Some(offset),size:bytes} = dataset.layout().map_err(integrity)? else
        {
            return Err(Error::Unsupported("외부 배열은 압축, 필터 및 외부 저장소가 없는 연속 배열이어야 합니다."));
        };
        let size = shape.iter().try_fold(element,|product,length| product.checked_mul(*length))
            .ok_or(Error::Resource("외부 배열의 선언 크기가 유한 범위를 넘었습니다."))?;
        let end = offset.checked_add(bytes).filter(|end| *end <= self.reader.len())
            .ok_or(Error::Integrity("외부 배열의 실제 데이터가 파일 범위를 벗어났습니다."))?;
        if !dataset.filters().is_empty() || offset < 8 || bytes != size || bytes == 0
        {
            return Err(Error::Unsupported("외부 HDF5 배열은 원문에 연속 저장한 고정 자료형이어야 합니다."));
        }
        if occupied.iter().any(|range| range.start < end && range.end > offset)
        {
            return Err(Error::Unsupported("외부 HDF5에 별칭 또는 겹치는 배열을 지원하지 않습니다."));
        }
        occupied.push(offset..end);
        Ok(Part {offset,bytes})
    }

    pub fn f64s(&self, part: Part, values: Range<u64>) -> Result<Vec<f64>>
    {
        let raw = self.range(part,8*values.start..8*values.end)?;
        Ok(raw.chunks_exact(8).map(|value| f64::from_le_bytes(value.try_into().expect("float64는 8바이트입니다."))).collect())
    }
}

/// @brief 지정한 자료 그룹과 배열 이름만 허용한다.
pub(super) fn children(group: &Group, groups: &[&str], arrays: &[&str]) -> Result<()>
{
    let compare = |actual: Vec<String>,expected: &[&str]| {
        actual.len() == expected.len() && actual.iter().map(String::as_str).collect::<BTreeSet<_>>()
            == expected.iter().copied().collect::<BTreeSet<_>>()
    };
    if !compare(group.groups().map_err(integrity)?,groups) || !compare(group.datasets().map_err(integrity)?,arrays)
        || !group.named_datatypes().map_err(integrity)?.is_empty()
    {
        return Err(Error::Unsupported("외부 HDF5의 그룹 또는 배열 목록이 지원 계약과 다릅니다."));
    }
    Ok(())
}

pub(super) fn integrity(_: impl std::fmt::Display) -> Error
{
    Error::Integrity("봉인 외부 HDF5의 구조 또는 블록을 확인할 수 없습니다.")
}

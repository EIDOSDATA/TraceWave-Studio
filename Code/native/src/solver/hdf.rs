//! @brief openEMS HDF5의 실수·허수 복합 자료형을 명시된 배열 크기로 읽는다.

use super::Complex;
use crate::{Error, Result};
use hdf5_pure::{Dataset, Datatype, make_f32_type, make_f64_type};

pub(crate) enum Precision
{
    Single,
    Double,
}

/// @brief 복소수의 실수·허수 멤버 이름, 순서와 부동소수점 자료형을 확인한다.
pub(crate) fn complex_width(dataset: &Dataset, precision: &Precision) -> Result<u32>
{
    let error = || Error::Integrity("openEMS HDF5의 복소 배열 모양 또는 형식이 다릅니다.");
    let Datatype::Compound {size,members} = dataset.datatype().map_err(|_| error())? else
    {
        return Err(error());
    };
    let (width, scalar) = match precision
    {
        Precision::Single => (4, make_f32_type()),
        Precision::Double => (8, make_f64_type()),
    };
    if size != 2 * width || members.len() != 2 || members.iter().zip([("r",0),("i",u64::from(width))])
        .any(|(member,(name,offset))| member.name != name || member.byte_offset != offset || member.datatype != scalar)
    {
        return Err(error());
    }
    Ok(size)
}

/// @brief HDF5가 선언한 형식, 크기, 순서를 확인한 뒤 복소 배열을 읽는다.
pub(super) fn complex_values(dataset: &Dataset, shape: &[u64], precision: Precision) -> Result<Vec<Complex>>
{
    let error = || Error::Integrity("openEMS HDF5의 복소 배열 모양 또는 형식이 다릅니다.");
    if dataset.shape().map_err(|_| error())? != shape
    {
        return Err(error());
    }
    let size = complex_width(dataset, &precision)?;
    let length = shape.iter().try_fold(u64::from(size), |total, size| total.checked_mul(*size)).ok_or_else(error)?;
    let raw = dataset.read_raw().map_err(|_| error())?;
    if raw.len() as u64 != length
    {
        return Err(error());
    }
    raw.chunks_exact(size as usize).map(|record| match precision
    {
        Precision::Single => Ok([
            f64::from(f32::from_le_bytes(record[..4].try_into().map_err(|_| error())?)),
            f64::from(f32::from_le_bytes(record[4..].try_into().map_err(|_| error())?)),
        ]),
        Precision::Double => Ok([
            f64::from_le_bytes(record[..8].try_into().map_err(|_| error())?),
            f64::from_le_bytes(record[8..].try_into().map_err(|_| error())?),
        ]),
    }).collect()
}

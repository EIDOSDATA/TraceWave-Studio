//! @brief 봉인한 내부 필드의 실제 격자점 수와 성분별 Yee 좌표를 대조한다.

use super::{FORMAT, MAX_FIELD_POINTS, increasing};
use crate::{Error, Result};
use serde_json::Value;

/// @brief 마지막 변의 끝점까지 확인하고 실제 상한 초과와 원래 기록점 수의 불일치를 구분한다.
pub(super) fn recorded_shape(mesh: &[Vec<f64>;3], starts: [usize;3], stops: [usize;3], count: &Value)
    -> Result<[usize;3]>
{
    if mesh.iter().enumerate().any(|(axis, lines)|
    {
        !(3..=257).contains(&lines.len()) || !increasing(lines)
            || starts[axis] > stops[axis] || stops[axis] >= lines.len() - 1
    })
    {
        return Err(FORMAT);
    }
    let shape: [usize;3] = std::array::from_fn(|axis| stops[axis] - starts[axis] + 1);
    let points = shape.iter().product::<usize>();
    if points > MAX_FIELD_POINTS
    {
        return Err(Error::Resource("내부 필드는 최대 4096개 기록점까지 조회합니다."));
    }
    if count.as_u64() != Some(points as u64)
    {
        return Err(Error::Integrity("봉인한 필드의 기록점 수가 세 축의 실제 격자점 수와 다릅니다."));
    }
    Ok(shape)
}

/// @brief HDF5 좌표를 대조하고 E의 변 중앙 또는 H의 기본 격자선 위치를 되돌린다.
pub(super) fn component_axis(recording: &Value, axis: usize, magnetic: bool, lines: &[f64], values: &[f64])
    -> Result<Vec<f64>>
{
    let count = values.len();
    if count == 0 || lines.len() != count + 1 || !increasing(values)
    {
        return Err(FORMAT);
    }
    let expected: Vec<_> = if magnetic
    {
        lines.windows(2).map(|pair| (pair[0] + pair[1]) * 0.5).collect()
    }
    else
    {
        lines[..count].to_vec()
    };
    if values.iter().zip(&expected).any(|(actual, planned)| (actual - planned).abs() > 1e-9)
        || recording["start_mm"][axis].as_f64().is_none_or(|value| (value - expected[0]).abs() > 1e-9)
        || recording["stop_mm"][axis].as_f64().is_none_or(|value| (value - expected[count - 1]).abs() > 1e-9)
    {
        return Err(FORMAT);
    }
    let coordinates: Vec<_> = if magnetic
    {
        lines[..count].to_vec()
    }
    else
    {
        values.iter().zip(values.iter().skip(1).chain(lines.last())).map(|(left,right)| (left + right) * 0.5).collect()
    };
    if !increasing(&coordinates)
    {
        return Err(FORMAT);
    }
    Ok(coordinates)
}

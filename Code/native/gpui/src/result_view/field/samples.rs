//! @brief 관심 영역만 행 순서로 읽고 표본 번호와 좌표를 원본 단면에 대조한다.

mod region;

use super::{AXES, IN_PLANE_AXES, array, geometry::edges};
pub(super) use region::Region;
use serde_json::{Value, json};

const INVALID: &str = "봉인 단면의 원본, 좌표 또는 복소 표본 격자가 기록 정보와 다릅니다.";

#[derive(Clone, Copy)]
pub(super) struct Sample
{
    pub(super) complex: Option<[f64; 2]>,
    pub(super) magnitude: Option<f64>,
    pub(super) phase: Option<f64>,
}

impl Sample
{
    /// @brief 원본의 위상 미정과 유한하지 않은 표본을 전계가 0인 경우와 구분한다.
    fn read(page: &Value, row: usize, column: usize) -> Option<Self>
    {
        let value = &page["values_ri"][row][column];
        let magnitude = &page["magnitude"][row][column];
        let phase = &page["phase_deg"][row][column];
        let state = page["state"][row][column].as_str()?;
        if state == "nonfinite" && value.is_null() && magnitude.is_null() && phase.is_null()
        {
            return Some(Self { complex: None, magnitude: None, phase: None });
        }
        let [real, imaginary] = value.as_array()?.as_slice() else
        {
            return None;
        };
        let complex = [real.as_f64()?, imaginary.as_f64()?];
        let magnitude = magnitude.as_f64()?;
        let phase = match state
        {
            "valid" if magnitude > 0. => Some(phase.as_f64()?),
            "zero_magnitude_phase_undefined" if magnitude == 0. && phase.is_null() => None,
            _ => return None,
        };
        Some(Self { complex: Some(complex), magnitude: Some(magnitude), phase })
    }
}

/// @brief 표시하는 영역의 색 눈금과 최대점 이동은 원본에서 읽은 같은 표본을 사용한다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Peak
{
    pub(super) index: usize,
    pub(super) magnitude: f64,
}

impl Peak
{
    /// @brief 가로축이 먼저 증가하는 순서에서 동률은 첫 표본을 택하고 유효한 영점도 포함한다.
    fn first(samples: &[Sample]) -> Option<Self>
    {
        let mut peak = None;
        for (index, sample) in samples.iter().enumerate()
        {
            if let Some(magnitude) = sample.magnitude
                && peak.is_none_or(|best: Self| magnitude > best.magnitude)
            {
                peak = Some(Self { index, magnitude });
            }
        }
        peak
    }
}

pub(super) struct PlaneImage
{
    pub(super) dimensions: [usize; 2],
    pub(super) region: Region,
    pub(super) u: Vec<f64>,
    pub(super) v: Vec<f64>,
    pub(super) u_edges: Vec<f64>,
    pub(super) v_edges: Vec<f64>,
    pub(super) samples: Vec<Sample>,
    pub(super) peak: Option<Peak>,
    pub(super) frequency_hz: f64,
    pub(super) position_mm: f64,
}

/// @brief 같은 길이의 다른 구간이나 축이 응답에 섞이면 해당 단면 전체를 거절한다.
fn matches_axis(axis: &Value, coordinates: &Value, indices: &Value, start: usize, count: usize) -> bool
{
    let indices = array(indices);
    indices.len() == count && indices.iter().enumerate().all(|(offset, index)| *index == start + offset)
        && array(coordinates) == &array(axis)[start..start + count]
}

impl PlaneImage
{
    /// @brief 셀 경계는 원래 격자의 이웃으로 정하고 색 범위는 요청한 영역의 유한한 표본에서 구한다.
    pub(super) fn read(
        monitor: &Value, component: &Value, normal: usize, plane: usize, region: Region,
        mut fetch: impl FnMut(&Value) -> Result<Value, String>,
    ) -> Result<Self, String>
    {
        let [u_axis, v_axis] = *IN_PLANE_AXES.get(normal).ok_or(INVALID)?;
        let coordinates = &component["coordinates_mm"];
        let dimensions = [u_axis, v_axis].map(|key| array(&coordinates[key]).len());
        if !region.fits(dimensions[0], dimensions[1]) || !monitor["source_ref"]["sha256"].is_string()
        {
            return Err(INVALID.to_owned());
        }
        let axis = |key: &str, start: usize, count: usize| -> Result<_, String>
        {
            let line: Vec<f64> = serde_json::from_value(coordinates[key].clone()).map_err(|_| INVALID)?;
            let boundaries = edges(&line).ok_or(INVALID)?;
            let end = start + count;
            Ok((line[start..end].to_vec(), boundaries[start..=end].to_vec()))
        };
        let (u, u_edges) = axis(u_axis, region.u_start, region.u_count)?;
        let (v, v_edges) = axis(v_axis, region.v_start, region.v_count)?;
        let position_mm = coordinates[AXES[normal]][plane].as_f64().ok_or(INVALID)?;
        let frequency_hz = monitor["frequency_hz"][0].as_f64().filter(|value| *value > 0.).ok_or(INVALID)?;
        let mut samples = Vec::with_capacity(u.len() * v.len());
        for Region { u_start, u_count, v_start, v_count } in region.pages()
        {
            let selection = json!({
                "monitor_id": monitor["monitor_id"], "frequency_index": 0, "component": component["component"],
                "plane": {"normal_axis": AXES[normal], "index": plane},
                "roi": {"u_start":u_start, "u_count":u_count, "v_start":v_start, "v_count":v_count}, "stride": 1,
            });
            let page = fetch(&selection)?;
            if page["selection"] != selection || page["source_ref"] != monitor["source_ref"]
                || page["unit"] != monitor["unit"] || page["frequency_hz"] != monitor["frequency_hz"][0]
                || page["normal_position_mm"] != coordinates[AXES[normal]][plane]
                || page["u_axis"] != u_axis || page["v_axis"] != v_axis
                || !matches_axis(&coordinates[u_axis], &page["u_coordinates_mm"], &page["u_indices"], u_start, u_count)
                || !matches_axis(&coordinates[v_axis], &page["v_coordinates_mm"], &page["v_indices"], v_start, v_count)
            {
                return Err(INVALID.to_owned());
            }
            for key in ["values_ri", "magnitude", "phase_deg", "state"]
            {
                let grid = array(&page[key]);
                if grid.len() != v_count || grid.iter().any(|row| array(row).len() != u_count)
                {
                    return Err(INVALID.to_owned());
                }
            }
            for row in 0..v_count
            {
                for column in 0..u_count
                {
                    samples.push(Sample::read(&page, row, column).ok_or(INVALID)?);
                }
            }
        }
        let peak = Peak::first(&samples);
        Ok(Self { dimensions, region, u, v, u_edges, v_edges, samples, peak, frequency_hz, position_mm })
    }
}

//! @brief 원본 단면의 모든 행을 순서대로 읽어 좌표와 복소 표본을 함께 검증한다.

use super::{AXES, IN_PLANE_AXES, array, geometry::edges};
use serde_json::{Value, json};

/// @brief 공개 응답의 256 KiB 한도 안에서 복소수와 위상 배열까지 한 번에 읽을 표본 수다.
const PAGE_SAMPLES: usize = 1024;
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

pub(super) struct PlaneImage
{
    pub(super) u: Vec<f64>,
    pub(super) v: Vec<f64>,
    pub(super) u_edges: Vec<f64>,
    pub(super) v_edges: Vec<f64>,
    pub(super) samples: Vec<Sample>,
    pub(super) peak: Option<f64>,
    pub(super) frequency_hz: f64,
    pub(super) position_mm: f64,
}

impl PlaneImage
{
    /// @brief 긴 축도 끝점을 생략하지 않고 연속 행으로 나누며 전체 단면에서 색 범위를 구한다.
    pub(super) fn read(
        monitor: &Value, component: &Value, normal: usize, plane: usize,
        mut fetch: impl FnMut(&Value) -> Result<Value, String>,
    ) -> Result<Self, String>
    {
        let [u_axis, v_axis] = IN_PLANE_AXES[normal];
        let coordinates = &component["coordinates_mm"];
        let axis = |key: &str| -> Result<Vec<f64>, String>
        {
            serde_json::from_value(coordinates[key].clone()).map_err(|_| INVALID.to_owned())
        };
        let u = axis(u_axis)?;
        let v = axis(v_axis)?;
        let u_edges = edges(&u).ok_or(INVALID)?;
        let v_edges = edges(&v).ok_or(INVALID)?;
        let position_mm = coordinates[AXES[normal]][plane].as_f64().ok_or(INVALID)?;
        let frequency_hz = monitor["frequency_hz"][0].as_f64().filter(|value| *value > 0.).ok_or(INVALID)?;
        let page_rows = PAGE_SAMPLES / u.len();
        if page_rows == 0 || !monitor["source_ref"]["sha256"].is_string()
        {
            return Err(INVALID.to_owned());
        }
        let mut samples = Vec::with_capacity(u.len() * v.len());
        for start in (0..v.len()).step_by(page_rows)
        {
            let rows = page_rows.min(v.len() - start);
            let selection = json!({
                "monitor_id": monitor["monitor_id"], "frequency_index": 0, "component": component["component"],
                "plane": {"normal_axis": AXES[normal], "index": plane},
                "roi": {"u_start": 0, "u_count": u.len(), "v_start": start, "v_count": rows}, "stride": 1,
            });
            let page = fetch(&selection)?;
            if page["selection"] != selection || page["source_ref"] != monitor["source_ref"]
                || page["unit"] != monitor["unit"] || page["frequency_hz"] != monitor["frequency_hz"][0]
                || page["normal_position_mm"] != coordinates[AXES[normal]][plane]
                || page["u_axis"] != u_axis || page["v_axis"] != v_axis
                || page["u_coordinates_mm"] != coordinates[u_axis]
                || array(&page["v_coordinates_mm"]) != &array(&coordinates[v_axis])[start..start + rows]
            {
                return Err(INVALID.to_owned());
            }
            for key in ["values_ri", "magnitude", "phase_deg", "state"]
            {
                let grid = array(&page[key]);
                if grid.len() != rows || grid.iter().any(|row| array(row).len() != u.len())
                {
                    return Err(INVALID.to_owned());
                }
            }
            for row in 0..rows
            {
                for column in 0..u.len()
                {
                    samples.push(Sample::read(&page, row, column).ok_or(INVALID)?);
                }
            }
        }
        let peak = samples.iter().filter_map(|sample| sample.magnitude).reduce(f64::max);
        Ok(Self { u, v, u_edges, v_edges, samples, peak, frequency_hz, position_mm })
    }
}

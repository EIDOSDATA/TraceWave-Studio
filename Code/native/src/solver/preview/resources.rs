//! @brief 봉인한 PCB의 격자와 실행 조건을 대조한 후 메모리·시간·출력량을 추정한다.

use crate::solver::{NativeCase, RAW_LIMIT, field, plans::MAX_RUN_SECONDS, radiation};
use crate::{Error, Result};
use serde_json::{Value, json};

/// @brief 같은 계획에서 확인한 실제 격자와 사용자 지정 시간 한도를 함께 보유한다.
pub(super) struct GridReview<'a>
{
    pub(super) case: NativeCase,
    wall_limit: &'a Value,
}

impl<'a> GridReview<'a>
{
    /// @brief 축이나 급전을 인덱싱하기 전에 네이티브 입력과 계획의 격자·비용 근거를 확인한다.
    pub(super) fn read(plan: &'a Value) -> Result<Self>
    {
        let case: NativeCase = serde_json::from_value(plan["case"]["native"].clone())?;
        case.validate()?;
        let resource = &plan["resource_estimate"];
        let lines = case.mesh_mm.each_ref().map(Vec::len);
        let cells = lines.into_iter().map(|count| count - 1).product::<usize>();
        if resource["grid_line_counts"] != json!(lines) || resource["cells"] != cells
            || resource["port_excitations"] != case.ports.len() || resource["threads"] != 2
        {
            return Err(Error::Integrity("계획의 격자선·셀 수 또는 실행 조건이 실제 해석 입력과 다릅니다."));
        }
        let wall_limit = &resource["max_wall_time_seconds"];
        if wall_limit.as_f64().is_none_or(|seconds| !(seconds > 0.0 && seconds <= MAX_RUN_SECONDS as f64))
        {
            return Err(Error::Integrity("계획의 실행 시간 한도가 네이티브 해석 범위를 벗어났습니다."));
        }
        Ok(Self { case, wall_limit })
    }

    /// @brief 최대 시간 단계의 예상 소요 시간과 계획에서 제한한 실행 시간을 구분한다.
    pub(super) fn costs(&self, fields: Option<&field::Recording>, radiation: Option<&radiation::Recording<'_>>)
        -> [Value; 2]
    {
        let case = &self.case;
        let points = case.mesh_mm.iter().map(Vec::len).product::<usize>();
        let memory = 128 * 1024 * 1024 + points * 160;
        let ports = case.ports.len();
        let steps = case.timesteps as usize;
        let work = points as u64 * u64::from(case.timesteps) * ports as u64;
        let mut bytes = 64 * 1024 + 8 * steps + 24 * case.mesh_mm.iter().map(Vec::len).sum::<usize>();
        if let Some(recording) = fields
        {
            let field = recording.report();
            bytes += 64 * 1024 + 24 * field["point_count"].as_u64().unwrap_or_default() as usize;
            if field["magnetic"].is_object()
            {
                bytes += 64 * 1024 + 24 * field["magnetic"]["point_count"].as_u64().unwrap_or_default() as usize;
            }
        }
        if let Some(recording) = radiation
        {
            let surface = recording.report();
            let counts: Vec<_> = case.mesh_mm.iter().enumerate().map(|(axis, lines)|
            {
                let lo = surface["start_mm"][axis].as_f64().unwrap_or(f64::NEG_INFINITY);
                let hi = surface["stop_mm"][axis].as_f64().unwrap_or(f64::INFINITY);
                lines.partition_point(|&value| value <= hi) - lines.partition_point(|&value| value < lo)
            }).collect();
            let area = counts[0]*counts[1] + counts[1]*counts[2] + counts[0]*counts[2];
            bytes += 12 * 16 * 1024 + 96 * area * surface["frequency_hz"].as_array().map_or(0,Vec::len);
        }
        let package_limit = Value::Null;
        [json!({"kind":"initial_estimate_not_measured","estimated_grid_points":points,"estimated_memory_bytes":memory,
            "max_wall_time_seconds":self.wall_limit,"max_output_bytes":package_limit,"max_artifact_bytes":RAW_LIMIT}),
         json!({"schema":"rfad.pcb-execution-cost/0.1","time_basis":"reference_throughput_at_max_timesteps",
            "wall_seconds_low":work as f64 / 25_500_000.0,"wall_seconds_high":work as f64 / 8_500_000.0,
            "memory_bytes":memory,"raw_output_bytes":bytes*ports*ports,"max_timesteps":steps,"num_threads":2,
            "plan_wall_limit_seconds":self.wall_limit,"package_limit_bytes":package_limit})]
    }
}

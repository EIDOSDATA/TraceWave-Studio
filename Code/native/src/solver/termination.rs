//! @brief openEMS의 종료 로그와 반복 통계를 대조해 잔류 에너지 기준 도달 여부를 확인한다.

use super::{RAW_LIMIT, read_run_file};
use crate::{Error, Result};
use serde_json::{Value, json};
use std::path::Path;

#[cfg(test)]
mod tests;

/// @brief 표시 자릿수가 다른 목표와 감쇠에 기존 고정 PEC 판독기의 dB 허용차를 적용한다.
const LOG_TOLERANCE_DB: f64 = 0.011;

/// @brief 현재 급전의 종료 단계와 통계가 일치할 때만 네이티브 실행의 완료 근거를 만든다.
pub(super) fn pcb_column(directory: &Path, log: &str, limit: u32, ratio: f64, port: usize,
    pid: u32, elapsed: f64) -> Result<Value>
{
    let steps = elapsed_iterations(log)
        .ok_or(Error::Solver("네이티브 해석의 종료 반복 수를 한 건으로 확인할 수 없습니다."))?;
    if steps >= limit || log.contains("Max. number of timesteps was reached before the end-criteria")
    {
        return Err(Error::Diagnostic
        {
            code: "E_SOLVER", message: "네이티브 해석이 잔류 에너지 조건에 도달하지 못했습니다.",
            details: json!({"native_termination":{"state":"energy_threshold_unmet", "excited_port":port,
                "process_id":pid, "timesteps":steps, "max_timesteps":limit,
                "target_energy_ratio":ratio, "elapsed_seconds":elapsed}}),
        });
    }
    if reached(log, steps, ratio).is_none()
    {
        return Err(Error::Solver("급전의 잔류 에너지 종료 근거와 지정한 기준 또는 반복 수가 다릅니다."));
    }
    let raw = read_run_file(directory, "openEMS_stats.txt", RAW_LIMIT)?;
    let text = std::str::from_utf8(&raw).map_err(|_| Error::Solver("급전 종료 통계가 UTF-8 형식과 다릅니다."))?;
    if recorded_iterations(text) != Some(steps)
    {
        return Err(Error::Solver("급전의 종료 로그와 openEMS 통계에 기록된 반복 수가 다릅니다."));
    }
    Ok(json!({"process_id":pid, "state":"end_criterion_reached", "timesteps":steps, "elapsed_seconds":elapsed}))
}

/// @brief 단일 실행 시간 요약의 반복 수만 얻고 중복된 행이나 0단계는 거부한다.
fn elapsed_iterations(log: &str) -> Option<u32>
{
    let mut rows = log.lines().filter_map(|line| line.trim().strip_prefix("Time for "));
    let (number, _) = rows.next()?.split_once(" iterations with ")?;
    let steps = number.parse::<u32>().ok()?;
    (steps > 0 && rows.next().is_none()).then_some(steps)
}

/// @brief 계산 단계별 진행 표와 구별해 최종 통계 파일에 기록된 반복 수 하나만 읽는다.
fn recorded_iterations(text: &str) -> Option<u32>
{
    let mut rows = text.lines().filter_map(|line| line.trim().strip_suffix("% number of iterations"));
    let steps = rows.next()?.trim().parse::<u32>().ok()?;
    (steps > 0 && rows.next().is_none()).then_some(steps)
}

/// @brief PCB와 고정 PEC의 목표 dB, 계산 단계 및 실제 감쇠를 대조하고 판정에 쓴 원문을 유지한다.
pub(super) fn reached(log: &str, steps: u32, ratio: f64) -> Option<([&str; 3], f64)>
{
    let lower = log.to_ascii_lowercase();
    if ["checkabortcond", "aborting simulation", "max. number of timesteps was reached", "fallback to pec"]
        .into_iter().any(|token| lower.contains(token))
        || !log.contains("Exact-endcriteria: evaluating the end criteria every ")
    {
        return None;
    }
    let prefix = "RunFDTD: end-criteria of -";
    let mut stops = log.lines().filter_map(|line| line.trim().strip_prefix(prefix));
    let (goal, rest) = stops.next()?.split_once("dB reached after ")?;
    let (iterations, decay) = rest.split_once(" timesteps (-")?;
    let decay = decay.strip_suffix("dB)")?;
    let target_db = -10.0 * ratio.log10();
    let goal_db = goal.parse::<f64>().ok()?;
    let decay_db = decay.parse::<f64>().ok()?;
    if stops.next().is_some() || !target_db.is_finite() || !goal_db.is_finite()
        || (goal_db - target_db).abs() > LOG_TOLERANCE_DB
        || decay_db.is_nan() || decay_db + LOG_TOLERANCE_DB < target_db
        || iterations.parse::<u32>().ok() != Some(steps)
    {
        return None;
    }
    Some(([goal, iterations, decay], decay_db))
}

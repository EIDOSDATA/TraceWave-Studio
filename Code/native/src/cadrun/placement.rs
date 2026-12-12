//! @brief AP242 게시와 재수신에서 외부 물체별 간격과 두 근거점의 실제 거리를 대조한다.

use crate::{Error, Result};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
mod tests;

pub(super) const TOLERANCE_MM: f64 = 1e-6;

/// @brief 형상 대응표에 포함한 모든 몸체와 외부 물체가 검증 자료에 각각 한 번씩 있는지 확인한다.
pub(crate) fn check_publication(mapping: &Value, report: &Value) -> Result<()>
{
    let map = mapping.as_array().ok_or(Error::Integrity("STEP 원본 몸체 대응표가 없습니다."))?;
    let bodies = report["bodies"].as_array().ok_or(Error::Integrity("STEP 검증 몸체 목록이 없습니다."))?;
    let names: BTreeSet<_> = map.iter().filter_map(|body| body["id"].as_str()).collect();
    let received: BTreeSet<_> = bodies.iter().filter_map(|body| body["id"].as_str()).collect();
    if names.is_empty() || names.len() != map.len() || received.len() != bodies.len() || received != names
    {
        return Err(Error::Integrity("STEP 원본과 검증한 몸체의 식별자 또는 수가 다릅니다."));
    }
    let placements = checked(report, &names)?;
    let expected: BTreeSet<_> = map.iter().filter(|body| body["role"] == "environment")
        .filter_map(|body| body["id"].as_str()).collect();
    if expected.iter().ne(placements.keys())
    {
        return Err(Error::Integrity("STEP에 포함한 외부 물체와 간격을 확인한 물체가 다릅니다."));
    }
    Ok(())
}

/// @brief 같은 식별자의 중복 행이나 근거점과 맞지 않는 간격을 정상 행 뒤에 숨기지 않는다.
pub(super) fn checked<'a>(report: &'a Value, names: &BTreeSet<&str>) -> Result<BTreeMap<&'a str, &'a Value>>
{
    let mut rows = BTreeMap::new();
    let Some(placements) = report.get("environment_placement") else
    {
        return Ok(rows);
    };
    for row in placements.as_array().ok_or(Error::Integrity("외부 물체의 간격 목록이 올바르지 않습니다."))?
    {
        let id = row["id"].as_str().ok_or(Error::Integrity("외부 물체의 식별자가 없습니다."))?;
        let gap = row["clearance_mm"].as_f64().filter(|gap| gap.is_finite() && *gap >= 0.)
            .ok_or(Error::Integrity("외부 물체의 간격은 유한한 음이 아닌 수여야 합니다."))?;
        let relation = if gap <= TOLERANCE_MM
        {
            "touching"
        }
        else
        {
            "separated"
        };
        if !names.contains(id) || rows.insert(id, row).is_some()
            || row["nearest_id"].as_str().is_none_or(|other| id == other || !names.contains(other))
            || row["relation"] != relation || row["electrical_connection"] != "not_evaluated"
            || distance(&row["witness_points_mm"]).is_none_or(|value| (gap - value).abs() > TOLERANCE_MM)
        {
            return Err(Error::Integrity("외부 물체의 식별자, 간격 또는 근거점이 일치하지 않습니다."));
        }
    }
    Ok(rows)
}

/// @brief 같은 최솟값을 갖는 다른 점 쌍도 허용하도록 위치 대신 두 점 간 거리를 계산한다.
fn distance(pair: &Value) -> Option<f64>
{
    let points = pair.as_array()?;
    if points.len() != 2 || !points.iter().all(|point| point.as_array().is_some_and(|xyz| xyz.len() == 3))
    {
        return None;
    }
    let mut length = 0.0_f64;
    for axis in 0..3
    {
        let delta = points[0][axis].as_f64()? - points[1][axis].as_f64()?;
        length = length.hypot(delta);
    }
    length.is_finite().then_some(length)
}

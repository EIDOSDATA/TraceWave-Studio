//! @brief 명시 범위가 원래 선형 축 전체와 정확히 일치할 때 직접 표본을 보존한다.

use super::{Error, Result, Value, frequencies};
use crate::project::{network_page::linear_targets, study::linear_samples};

/// @brief 기존 측정 가중합을 기본으로 두고 목표·해석 축의 완전 일치만 인정한다.
pub(super) fn samples(start: f64, stop: f64, count: usize, original: &Value) -> Result<Vec<f64>>
{
    let source = frequencies(original)?;
    if source.len() == count && source[0] == start && source[count - 1] == stop
        && (source == linear_targets(start, stop, count) || source == linear_samples(start, stop, count))
    {
        return Ok(source);
    }
    let mut result = Vec::with_capacity(count);
    result.push(start);
    for index in 1..count - 1
    {
        let weight = index as f64 / (count - 1) as f64;
        let value = (1.0 - weight) * start + weight * stop;
        if !value.is_finite()
        {
            return Err(Error::Numeric("명시 주파수 범위가 유한 수치를 벗어났습니다."));
        }
        result.push(value);
    }
    result.push(stop);
    Ok(result)
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 7점과 8점에서 목표와 해석 순서를 보존하고 임의의 한 비트 차이를 흡수하지 않는다.
    #[test]
    fn exact_source_grid_preserves_recorded_points_without_tolerance() -> Result<()>
    {
        for (stop, count) in [(3e9, 8), (4e9, 7)]
        {
            let targets = linear_targets(2e9, stop, count);
            let solver = linear_samples(2e9, stop, count);
            let legacy = samples(2e9, stop, count, &json!([2e9, stop]))?;
            for grid in [&targets, &solver, &legacy]
            {
                let selected = samples(2e9, stop, count, &json!(grid))?;
                assert_eq!(selected, *grid);
                let mut data = json!({
                    "frequency_hz":grid, "port_ids":["P1"], "z0_ohm":null,
                    "values_ri":vec![[[[0.25,0.]]];count], "valid_mask":vec![[[true]];count],
                    "sample_status":vec![[["valid"]];count], "sample_origin":vec!["measured";count]
                });
                let original = data.clone();
                super::super::interpolate(&mut data, &json!(selected), &json!(1e6))?;
                assert_eq!(data, original);
            }
            let mut changed = targets.clone();
            changed[1] = changed[1].next_up();
            changed[2] = changed[2].next_down();
            assert_ne!(changed, legacy);
            assert_eq!(samples(2e9, stop, count, &json!(changed))?, legacy);
        }
        Ok(())
    }
}

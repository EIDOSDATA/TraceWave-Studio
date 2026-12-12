//! @brief 인접 격자의 반사 최소점과 양옆 직접 표본에서 공진 이동을 판정한다.

use super::{ReflectionSample, complex};
use crate::{Error, Result};
use serde_json::{Value, json};

struct Resonance
{
    report: Value,
    bracket: Option<[f64; 3]>,
}

/// @brief 유일한 엄격한 내부 최솟값이 전체 최솟값일 때만 주파수 구간을 정한다.
fn minimum(samples: &[ReflectionSample]) -> Result<Resonance>
{
    let magnitudes: Vec<_> = samples.iter()
        .map(|sample| complex(sample).map(|[re, im]| re.hypot(im))).collect::<Result<_>>()?;
    let smallest = magnitudes.iter().copied().fold(f64::INFINITY, f64::min);
    let minima: Vec<_> = magnitudes.windows(3).enumerate().filter(|(_, triple)| triple[1] < triple[0] && triple[1] < triple[2])
        .map(|(index, _)| index + 1).collect();
    if let [index] = minima.as_slice()
        && magnitudes[*index] == smallest && magnitudes.iter().filter(|&&value| value == smallest).count() == 1
    {
        let index = *index;
        let bracket = [samples[index - 1].frequency_hz, samples[index].frequency_hz, samples[index + 1].frequency_hz];
        return Ok(Resonance {report:json!({"status":"bracketed","frequency_hz":bracket[1],"sample_index":index,
            "bracket_hz":[bracket[0],bracket[2]],"s11_magnitude":smallest}),bracket:Some(bracket)});
    }
    let reason = if minima.len() > 1
    {
        "multiple_local_minima"
    }
    else
    {
        "no_unique_interior_global_minimum"
    };
    Ok(Resonance {report:json!({"status":"not_established","reason":reason,"interior_minimum_count":minima.len()}),bracket:None})
}

/// @brief 세밀한 격자의 주파수를 기준으로 두 주파수의 차를 먼저 구해 허용 경계의 반올림 오차를 줄인다.
fn relative_shift(coarse: f64, fine: f64) -> Result<f64>
{
    if !fine.is_finite() || fine <= 0.0
    {
        return Err(Error::Integrity("공진 이동의 기준 주파수는 유한한 양수여야 합니다."));
    }
    let delta = (fine - coarse).abs() / fine;
    if !delta.is_finite()
    {
        return Err(Error::Resource("공진 주파수의 상대 이동이 유한 범위를 벗어났습니다."));
    }
    Ok(delta)
}

/// @brief 표본 이동과 양 끝점에서 가능한 최대 이동을 구분해 저장한 허용값과 비교한다.
pub(super) fn assess(coarse: &[ReflectionSample], fine: &[ReflectionSample], limit: f64) -> Result<Value>
{
    let left = minimum(coarse)?;
    let right = minimum(fine)?;
    let mut report = json!({
        "left":left.report,"right":right.report,"status":"not_established",
        "sampled_relative_shift":null,"bracket_max_relative_shift":null
    });
    if let (Some([a0, a, a1]), Some([b0, b, b1])) = (left.bracket, right.bracket)
    {
        let relative = relative_shift(a, b)?;
        let bound = relative_shift(a0, b1)?.max(relative_shift(a1, b0)?);
        report["sampled_relative_shift"] = json!(relative);
        report["bracket_max_relative_shift"] = json!(bound);
        if relative > limit
        {
            report["status"] = json!("failed");
        }
        else if bound <= limit
        {
            report["status"] = json!("passed");
        }
        else
        {
            report["reason"] = json!("frequency_resolution_cannot_bound_resonance_shift");
        }
    }
    Ok(report)
}

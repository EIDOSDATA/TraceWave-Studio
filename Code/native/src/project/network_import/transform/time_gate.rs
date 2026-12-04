//! @brief 균일 복소 대역의 실제 지연 표본에 게이트를 적용하고 원래 주파수를 복원한다.

use super::*;
use rustfft::FftPlannerScalar;
use rustfft::num_complex::Complex64;
use std::f64::consts::FRAC_PI_2;

struct Gate
{
    weights: Vec<f64>,
    details: Value,
}

pub(super) fn run(source: &Value, supplied: &Value) -> Result<(Value,Vec<Value>,Value)>
{
    NetworkPage::decode(source)?;
    let options = normalized_options(supplied)?;
    let preserve_input = &options != supplied;
    if source["parameter_kind"] != "S"
    {
        return Err(Error::Unsupported("시간 게이트에는 S 자료와 시작·끝 지연 시간이 필요합니다."));
    }
    require_basis(source)?;
    let positive = match source["phasor_convention"].as_str()
    {
        Some("exp(+j*omega*t)") => true,
        Some("exp(-j*omega*t)") => false,
        _ => return Err(Error::Unsupported("시간 게이트에는 시간 위상 규약이 필요합니다.")),
    };
    let frequencies: Vec<f64> = serde_json::from_value(source["frequency_hz"].clone())?;
    let count = frequencies.len();
    let step = frequency_spacing(&frequencies)?;
    let ports = source["port_ids"].as_array().ok_or(Error::Integrity("시간 게이트의 포트 축이 없습니다."))?.len();
    let gate = gate_weights(&options, count, ports, step)?;
    validate_samples(source,count)?;
    let samples: Vec<Matrix> = serde_json::from_value(source["values_ri"].clone())?;
    let values = gated_spectra(samples,&gate.weights,ports,positive)?;

    let mut evidence = options;
    evidence.as_object_mut().ok_or(Error::Integrity("시간 게이트 입력 객체가 필요합니다."))?
        .extend(gate.details.as_object().ok_or(Error::Integrity("시간 게이트 진단 객체가 필요합니다."))?.clone());
    evidence["frequency_spacing_hz"] = json!(step);
    evidence["source_band_start_hz"] = json!(frequencies[0]);
    let engine = json!({"name":"TraceWave RustFFT","version":env!("CARGO_PKG_VERSION"),"rustfft_version":"6.4.1",
        "runtime_checked":true,"available":true,"condition_limit":CONDITION_LIMIT,"residual_limit":RESIDUAL_LIMIT});
    let mut result = source.clone();
    result["values_ri"] = json!(values);
    result["sample_origin"] = json!(vec!["derived";count]);
    let lineage = append_network_operation(&mut result,source,&evidence,&engine)?;
    if preserve_input
    {
        lineage["original_options"] = supplied.clone();
    }
    let diagnostics = frequencies.iter().map(|frequency| {
        let mut row = gate.details.clone();
        row["frequency_hz"] = json!(frequency);
        row["status"] = json!("valid");
        row
    }).collect();
    Ok((result,diagnostics,engine))
}

fn normalized_options(input: &Value) -> Result<Value>
{
    let keys = ["start_ns","stop_ns","taper_fraction","velocity_factor"];
    let allowed = |key: &str| key == "operation" || keys.contains(&key);
    if !input.as_object().is_some_and(|fields| fields.keys().all(|key| allowed(key))
        && ["start_ns","stop_ns"].iter().all(|key| fields.contains_key(*key)))
    {
        return Err(Error::Unsupported("시간 게이트에는 시작·끝 지연 시간이 필요합니다."));
    }
    let mut normalized = input.clone();
    for key in keys
    {
        if let Some(value) = input.get(key)
        {
            if let Some(text) = value.as_str()
            {
                normalized[key] = json!(parse_network_number(text.trim())?);
            }
            else if !value.as_f64().is_some_and(f64::is_finite)
            {
                return Err(Error::Schema("시간 게이트에는 유한한 숫자를 입력하십시오."));
            }
        }
    }
    Ok(normalized)
}

fn frequency_spacing(frequencies: &[f64]) -> Result<f64>
{
    let count = frequencies.len();
    if count < 4
    {
        return Err(Error::Conflict("시간 게이트에는 균일한 주파수 표본 4개 이상이 필요합니다."));
    }
    let last = frequencies[count-1];
    let step = (last - frequencies[0]) / (count-1) as f64;
    let neighbor = if last.next_up().is_finite() { last.next_up() } else { last.next_down() };
    let tolerance = (4.0 * (neighbor-last).abs()).max(step * 1e-10);
    if tolerance >= step / 100.0 || frequencies.windows(2).any(|pair| (pair[1] - pair[0] - step).abs() > tolerance)
    {
        return Err(Error::Conflict("시간 게이트에는 원래 주파수의 균일한 간격이 필요합니다."));
    }
    Ok(step)
}

fn gate_weights(options: &Value, count: usize, ports: usize, step: f64) -> Result<Gate>
{
    let start = options["start_ns"].as_f64().ok_or(Error::Schema("시작 지연이 필요합니다."))?;
    let stop = options["stop_ns"].as_f64().ok_or(Error::Schema("끝 지연이 필요합니다."))?;
    let taper = options["taper_fraction"].as_f64().unwrap_or(0.0);
    if !(0.0..=1.0).contains(&taper)
    {
        return Err(Error::Conflict("양끝 코사인 테이퍼의 전체 비율은 0~1이어야 합니다."));
    }
    let velocity = options["velocity_factor"].as_f64();
    if velocity.is_some_and(|value| !(0.0 < value && value <= 1.0))
    {
        return Err(Error::Conflict("군속도와 광속의 비는 0보다 크고 1 이하여야 합니다."));
    }
    let period = 1e9 / step;
    let half_period = period / 2.0;
    if !period.is_finite()
    {
        return Err(Error::Resource("주파수 간격으로 시간 주기를 표현할 수 없습니다."));
    }
    if !(-half_period <= start && start < stop && stop <= half_period)
    {
        return Err(Error::Conflict("게이트 시작과 끝을 한 시간 주기의 중심 범위에서 순서대로 지정하십시오."));
    }

    let delay_scale = 1.0 / (step * count as f64);
    let mut range = [f64::INFINITY,f64::NEG_INFINITY];
    let mut retained = 0;
    let mut weights = Vec::with_capacity(count);
    for index in 0..count
    {
        let bin = if index < count.div_ceil(2) {index as isize} else {index as isize - count as isize};
        let delay = (bin as f64 * delay_scale) * 1e9;
        if !(start <= delay && delay <= stop)
        {
            weights.push(0.0);
            continue;
        }
        retained += 1;
        range = [range[0].min(delay),range[1].max(delay)];
        let weight = if taper > 0.0
        {
            let distance = (delay - start).min(stop - delay);
            let phase = (distance / (stop - start) * 2.0 / taper).min(1.0);
            let sine = (phase * FRAC_PI_2).sin();
            sine * sine
        }
        else
        {
            1.0
        };
        weights.push(weight);
    }
    if retained == 0
    {
        return Err(Error::Conflict("선택 구간 안에 실제 지연 표본이 없습니다."));
    }
    let nonzero = weights.iter().filter(|weight| **weight > 0.0).count();
    if nonzero == 0
    {
        return Err(Error::Conflict("테이퍼가 모든 지연 표본을 제거합니다."));
    }
    let mut details = json!({"method":"complex_bandpass_rectangular_gate","retained_bins":retained,"total_bins":count,
        "time_step_ns":period / count as f64,"period_ns":period,"selected_bin_range_ns":range});
    if taper > 0.0
    {
        details["method"] = json!("complex_bandpass_tukey_gate");
        details["taper_fraction"] = json!(taper);
        details["nonzero_bins"] = json!(nonzero);
    }
    if let Some(velocity) = velocity
    {
        let path = range.map(|delay| delay * (299.792458 * velocity));
        if path.iter().any(|length| !length.is_finite())
        {
            return Err(Error::Resource("지연에서 환산한 거리가 유한 범위를 넘었습니다."));
        }
        details["reflection_distance_mm"] = json!(path.map(|length| length / 2.0));
        if ports > 1
        {
            details["transmission_path_mm"] = json!(path);
        }
    }
    Ok(Gate {weights,details})
}

fn validate_samples(source: &Value, count: usize) -> Result<()>
{
    let original = real_references(&source["z0_ohm"][0])?;
    for index in 0..count
    {
        if source["valid_mask"][index].as_array().into_iter().flatten().flat_map(|row| row.as_array().into_iter().flatten())
            .any(|mask| mask != true)
        {
            return Err(Error::Conflict("시간 게이트에는 누락과 특이점 없는 모든 복소 표본이 필요합니다."));
        }
        if real_references(&source["z0_ohm"][index])? != original
        {
            return Err(Error::Conflict("시간 게이트의 포트별 Z0는 모든 주파수에서 일정해야 합니다."));
        }
    }
    Ok(())
}

fn gated_spectra(mut values: Vec<Matrix>, weights: &[f64], ports: usize, positive: bool) -> Result<Vec<Matrix>>
{
    let count = weights.len();
    let mut planner = FftPlannerScalar::new();
    let forward = planner.plan_fft_forward(count);
    let inverse = planner.plan_fft_inverse(count);
    let (time,spectrum) = if positive {(inverse,forward)} else {(forward,inverse)};
    let mut buffer = vec![Complex64::new(0.0,0.0);count];
    let mut scratch = vec![Complex64::new(0.0,0.0);time.get_inplace_scratch_len().max(spectrum.get_inplace_scratch_len())];
    let finite = |value: &Complex64| value.re.is_finite() && value.im.is_finite();
    for row in 0..ports
    {
        for column in 0..ports
        {
            for (target,matrix) in buffer.iter_mut().zip(&values)
            {
                let [real,imag] = matrix[row][column];
                *target = Complex64::new(real,imag);
            }
            time.process_with_scratch(&mut buffer,&mut scratch);
            if !buffer.iter().all(finite)
            {
                return Err(Error::Resource("시간 영역 표본이 유한한 복소 범위를 넘었습니다."));
            }
            for (sample,weight) in buffer.iter_mut().zip(weights)
            {
                *sample *= *weight / count as f64;
            }
            spectrum.process_with_scratch(&mut buffer,&mut scratch);
            if !buffer.iter().all(finite)
            {
                return Err(Error::Resource("시간 게이트 결과가 유한한 복소 범위를 넘었습니다."));
            }
            for (matrix,sample) in values.iter_mut().zip(&buffer)
            {
                matrix[row][column] = [sample.re,sample.im];
            }
        }
    }
    Ok(values)
}

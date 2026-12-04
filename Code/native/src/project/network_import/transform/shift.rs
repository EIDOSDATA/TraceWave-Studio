//! @brief 포트별 정합 선로의 복소 전파 계수로 S 기준면을 이동한다.

mod forms;

use super::*;
use crate::project::network_math::{ONE, is_named_mode, multiply_real, product, require_basis_for};
use std::f64::consts::{LN_10, TAU};

const C0: f64 = 299_792_458.0;
const FREE_SPACE_IMPEDANCE: f64 = 376.730_313_668;
const MAX_CYCLES: f64 = 5e7;
const MAX_LOG_GAIN: f64 = 300.0;

struct Line<'a>
{
    input: &'a Value,
    port: usize,
    coordinate_length_mm: Option<f64>,
    propagation: Propagation,
}

enum Propagation
{
    Fixed { delay: f64, gain: f64 },
    Sampled { factors: Vec<(Complex,f64)>, reference_tolerance: f64 },
}

impl Propagation
{
    fn factor(&self, sample: usize, frequency: f64, reference: f64, sign: f64) -> Result<Complex>
    {
        match self
        {
            Self::Fixed {delay,gain} => Ok(phasor(*gain, sign * TAU * centered_remainder(frequency * delay, 1.0))),
            Self::Sampled {factors,reference_tolerance} =>
            {
                let (factor,impedance) = factors[sample];
                if (reference - impedance).abs() > reference_tolerance * reference.abs().max(impedance.abs())
                {
                    return Err(Error::Conflict("주파수별 Z0와 정합 모드 임피던스가 다릅니다."));
                }
                Ok(factor)
            }
        }
    }
}

pub(super) fn run(source: &Value, options: &Value) -> Result<(Value, Vec<Value>, Value)>
{
    NetworkPage::decode(source)?;
    let options = forms::normalized(source,options).map_err(problem_error)?;
    if source["parameter_kind"] != "S" || !has_fields(&options,&["operation","lines"])
    {
        return Err(Error::Unsupported("정합 선로 기준면 이동에는 S 자료와 선로 조건이 필요합니다."));
    }
    require_basis_for(source, |mode| mode == "single_ended" || mode == "rectangular_te10" || is_named_mode(mode))?;
    let sign = match source["phasor_convention"].as_str()
    {
        Some("exp(+j*omega*t)") => -1.0,
        Some("exp(-j*omega*t)") => 1.0,
        _ => return Err(Error::Unsupported("기준면 이동의 시간과 위상 부호 규약이 필요합니다.")),
    };
    let ports = source["port_ids"].as_array().ok_or(Error::Integrity("원래 포트 축이 없습니다."))?;
    let frequencies: Vec<f64> = serde_json::from_value(source["frequency_hz"].clone())?;
    let original_planes = source["reference_planes"].as_array().ok_or(Error::Integrity("원래 기준면이 없습니다."))?;
    let rows = options["lines"].as_array().filter(|rows| (1..=ports.len()).contains(&rows.len()))
        .ok_or(Error::Schema("이동할 포트마다 하나의 정합 선로를 지정하십시오."))?;
    let mut used = BTreeSet::new();
    let mut lines = Vec::with_capacity(rows.len());
    let mut planes = original_planes.clone();
    for row in rows
    {
        let port = ports.iter().position(|id| *id == row["port_id"]).filter(|port| used.insert(*port))
            .ok_or(Error::Schema("현재 자료의 서로 다른 포트를 선택하십시오."))?;
        let line = prepare_line(row, source, port, &frequencies, sign)?;
        planes[port] = row["reference_plane"].clone();
        lines.push(line);
    }

    let samples: Vec<Vec<Vec<Option<Complex>>>> = serde_json::from_value(source["values_ri"].clone())?;
    let masks: Vec<Vec<Vec<bool>>> = serde_json::from_value(source["valid_mask"].clone())?;
    let mut values = Vec::with_capacity(frequencies.len());
    let mut diagnostics = Vec::with_capacity(frequencies.len());
    let mut factors = vec![ONE;ports.len()];
    for (index,frequency) in frequencies.iter().copied().enumerate()
    {
        let references = real_references(&source["z0_ohm"][index])?;
        let mut modal_samples = Vec::new();
        for line in &lines
        {
            factors[line.port] = line.propagation.factor(index,frequency,references[line.port],sign)?;
            if let Some(table) = line.input.get("modal")
            {
                let row = &table["samples"][index];
                modal_samples.push(json!({"port_id":ports[line.port],"mode":table["mode"],"frequency_hz":row[0],
                    "alpha_np_per_m":row[1],"beta_rad_per_m":row[2],"mode_impedance_ohm":row[3]}));
            }
        }
        let (matrix,count) = shifted(&samples[index],&masks[index],&factors)?;
        values.push(matrix);
        let state = if count == ports.len() * ports.len() {"valid"} else {"missing"};
        let mut diagnostic = json!({"frequency_hz":source["frequency_hz"][index],"status":state,
            "valid_channels":count,"operation":"shift_plane"});
        if !modal_samples.is_empty()
        {
            diagnostic["modal_samples"] = json!(modal_samples);
        }
        diagnostics.push(diagnostic);
    }
    let evidence = operation_evidence(source,&options,&lines)?;
    let engine = json!({"name":"rfad.matched-line-reference","version":"0.1","available":true});
    let mut result = source.clone();
    result["values_ri"] = json!(values);
    result["sample_origin"] = json!(vec!["derived";frequencies.len()]);
    result["reference_planes"] = json!(planes);
    append_network_operation(&mut result,source,&evidence,&engine)?;
    Ok((result,diagnostics,engine))
}

fn prepare_line<'a>(row: &'a Value, source: &Value, port: usize, frequencies: &[f64], sign: f64) -> Result<Line<'a>>
{
    let coordinate = row.get("segment").is_some();
    let distance = if coordinate {"segment"} else {"length_mm"};
    let fields = if row.get("modal").is_some()
    {
        vec!["port_id","reference_plane","modal",distance]
    }
    else if row.get("waveguide").is_some()
    {
        vec!["port_id","reference_plane","waveguide",distance]
    }
    else
    {
        vec!["port_id","reference_plane","phase_velocity_m_per_s","attenuation_db_per_m",distance]
    };
    if !has_fields(row,&fields)
    {
        return Err(Error::Schema("포트, 길이, 전파 조건과 새 기준면을 입력하십시오."));
    }
    let length_mm = if coordinate { segment_length(&row[distance])? } else { finite(&row[distance])? };
    let length = length_mm * 1e-3;
    authored_text(&row["reference_plane"],256)?;
    if length == 0.0 || row["reference_plane"] == source["reference_planes"][port]
    {
        return Err(Error::Unit("0이 아닌 이동 길이와 다른 기준면 이름을 입력하십시오."));
    }
    let mode = &source["port_modes"][port];
    let propagation = if let Some(modal) = row.get("modal")
    {
        Propagation::Sampled {factors:modal_factors(modal,source,mode,frequencies,length,sign)?,reference_tolerance:1e-8}
    }
    else if is_named_mode(mode)
    {
        return Err(Error::Conflict("이름 있는 단일 전파 모드의 분산 표가 필요합니다."));
    }
    else if let Some(waveguide) = row.get("waveguide")
    {
        if mode != "rectangular_te10"
        {
            return Err(Error::Conflict("직사각 도파관 TE10 포트 모드가 필요합니다."));
        }
        Propagation::Sampled {factors:guide_factors(waveguide,frequencies,length,sign)?,reference_tolerance:1e-5}
    }
    else
    {
        if mode == "rectangular_te10"
        {
            return Err(Error::Unsupported("TE10 모드의 기준면에는 도파관 단면이 필요합니다."));
        }
        fixed_factors(row,frequencies,length)?
    };
    Ok(Line {input:row,port,coordinate_length_mm:coordinate.then_some(length_mm),propagation})
}

fn fixed_factors(row: &Value, frequencies: &[f64], length: f64) -> Result<Propagation>
{
    let velocity = finite(&row["phase_velocity_m_per_s"])?;
    let loss = finite(&row["attenuation_db_per_m"])?;
    if velocity <= 0.0 || loss < 0.0
    {
        return Err(Error::Unit("양의 위상 속도와 0 이상의 감쇠가 필요합니다."));
    }
    let delay = length / velocity;
    let gain = -loss * (LN_10 / 20.0) * length;
    if !delay.is_finite() || delay.abs() * frequencies.last().copied().unwrap_or_default() > MAX_CYCLES
        || !gain.is_finite() || gain.abs() > MAX_LOG_GAIN
    {
        return Err(Error::Resource("정합 선로의 위상 또는 감쇠가 계산 범위를 넘었습니다."));
    }
    Ok(Propagation::Fixed {delay,gain})
}

fn guide_factors(guide: &Value, frequencies: &[f64], length: f64, sign: f64) -> Result<Vec<(Complex,f64)>>
{
    let keys = ["width_mm","height_mm","epsilon_r"];
    if !has_fields(guide,&keys)
    {
        return Err(Error::Schema("TE10 도파관의 내폭, 내높이와 상대 유전율이 필요합니다."));
    }
    let [width,height,epsilon] = keys.map(|key| finite(&guide[key]));
    let (width,height,epsilon) = (width?,height?,epsilon?);
    if !(0.0 < height && height < width && (1.0..=100.0).contains(&epsilon))
    {
        return Err(Error::Unit("TE10 도파관은 양의 내높이보다 큰 내폭과 1~100의 상대 유전율이 필요합니다."));
    }
    let index = epsilon.sqrt();
    let velocity = C0 / index;
    let cutoff = 500.0 * velocity / width;
    let upper = (2.0 * cutoff).min(500.0 * velocity / height);
    frequencies.iter().map(|frequency| {
        if !(cutoff < *frequency && *frequency < upper)
        {
            return Err(Error::Unsupported("모든 주파수는 TE10 차단 주파수와 다음 모드 차단 주파수 사이여야 합니다."));
        }
        let ratio = cutoff / frequency;
        let normal = ((1.0 - ratio) * (1.0 + ratio)).sqrt();
        let cycles = (frequency / velocity) * normal * length;
        if !cycles.is_finite() || cycles.abs() > MAX_CYCLES
        {
            return Err(Error::Resource("도파관 기준면의 위상이 계산 범위를 넘었습니다."));
        }
        let impedance = FREE_SPACE_IMPEDANCE / (index * normal);
        Ok((phasor(0.0,sign * TAU * centered_remainder(cycles,1.0)),impedance))
    }).collect()
}

fn modal_factors(table: &Value, source: &Value, mode: &Value, frequencies: &[f64], length: f64, sign: f64)
    -> Result<Vec<(Complex,f64)>>
{
    if !has_fields(table,&["mode","wave_definition","phasor_convention","source","samples"])
    {
        return Err(Error::Schema("모드 이름, 파 정의, 시간 규약, 출처와 분산 표본을 입력하십시오."));
    }
    if !is_named_mode(mode) || table["mode"] != *mode
    {
        return Err(Error::Conflict("포트의 사용자 모드 이름과 분산표의 모드가 다릅니다."));
    }
    if ["wave_definition","phasor_convention"].iter().any(|key| table[*key] != source[*key])
    {
        return Err(Error::Conflict("분산표와 원본의 파 정의 및 시간 위상 규약이 같아야 합니다."));
    }
    authored_text(&table["source"],1024)?;
    let rows = table["samples"].as_array().filter(|rows| rows.len() == frequencies.len())
        .ok_or(Error::Conflict("분산표의 모든 표본 주파수가 원래 축과 같아야 합니다."))?;
    rows.iter().zip(frequencies).map(|(row,frequency)| {
        let values: [f64;4] = serde_json::from_value(row.clone())
            .map_err(|_| Error::Schema("주파수, 감쇠, 위상 상수와 실수 모드 임피던스가 필요합니다."))?;
        let [hz,alpha,beta,impedance] = values;
        if hz != *frequency || hz <= 0.0
        {
            return Err(Error::Conflict("원래 주파수와 같은 순서의 양의 표본이 필요합니다."));
        }
        if alpha < 0.0 || beta <= 0.0 || impedance <= 0.0
        {
            return Err(Error::Unit("0 이상의 감쇠와 양의 위상 상수 및 모드 임피던스가 필요합니다."));
        }
        let gain = -alpha * length;
        let phase = sign * beta * length;
        if gain.abs() > MAX_LOG_GAIN || phase.abs() > MAX_CYCLES * TAU
        {
            return Err(Error::Resource("모드 선로의 감쇠 또는 위상이 계산 범위를 넘었습니다."));
        }
        Ok((phasor(gain,centered_remainder(phase,TAU)),impedance))
    }).collect()
}

fn operation_evidence(source: &Value, options: &Value, lines: &[Line<'_>]) -> Result<Value>
{
    let mut evidence = options.clone();
    evidence["source_reference_planes"] = source["reference_planes"].clone();
    evidence["matched_to_port_z0"] = json!(true);
    let mut coordinates = serde_json::Map::new();
    for (index,line) in lines.iter().enumerate()
    {
        if let Some(length) = line.coordinate_length_mm
        {
            let id = line.input["port_id"].as_str().ok_or(Error::Integrity("기준면 이동 포트 ID가 없습니다."))?;
            coordinates.insert(id.to_owned(),json!(length));
        }
        if let Some(original) = line.input.get("modal")
        {
            let table = &mut evidence["lines"][index]["modal"];
            let sample_hash = canonical_hash(&original["samples"])?;
            let sample_count = original["samples"].as_array().ok_or(Error::Integrity("분산표 표본 축이 없습니다."))?.len();
            table.as_object_mut().ok_or(Error::Integrity("분산표의 원래 형태가 없습니다."))?.remove("samples");
            table["samples_sha256"] = json!(sample_hash);
            table["sample_count"] = json!(sample_count);
            table["sample_source"] = json!("diagnostics.modal_samples");
        }
    }
    if !coordinates.is_empty()
    {
        evidence["coordinate_lengths_mm"] = Value::Object(coordinates);
    }
    Ok(evidence)
}

fn shifted(samples: &[Vec<Option<Complex>>], masks: &[Vec<bool>], factors: &[Complex])
    -> Result<(Vec<Vec<Option<Complex>>>, usize)>
{
    let mut rows = Vec::with_capacity(samples.len());
    let mut count = 0;
    for (i,row) in samples.iter().enumerate()
    {
        let mut converted = Vec::with_capacity(row.len());
        for (j,original) in row.iter().enumerate()
        {
            if masks[i][j]
            {
                let original = original.ok_or(Error::Integrity("유효 복소 표본의 값이 없습니다."))?;
                let value = product(original,product(factors[i],factors[j]));
                if !value.iter().all(|component| component.is_finite())
                {
                    return Err(Error::Resource("기준면 이동의 복소 크기가 표현 범위를 넘었습니다."));
                }
                count += 1;
                converted.push(Some(value));
            }
            else
            {
                converted.push(None);
            }
        }
        rows.push(converted);
    }
    Ok((rows,count))
}

fn segment_length(segment: &Value) -> Result<f64>
{
    let keys = ["from_mm","to_mm","outward"];
    if !has_fields(segment,&keys)
    {
        return Err(Error::Schema("현재 점, 새 점과 바깥 방향의 XYZ를 입력하십시오."));
    }
    let vector = |key: &str| -> Result<[f64;3]> {
        let xyz: [f64;3] = serde_json::from_value(segment[key].clone()).map_err(|_| Error::Schema("XYZ 세 수치가 필요합니다."))?;
        if xyz.iter().any(|value| value.abs() > 1e6)
        {
            return Err(Error::Resource("기준면 좌표와 방향 성분의 입력 상한을 초과했습니다."));
        }
        Ok(xyz)
    };
    let (start,stop,direction) = (vector(keys[0])?,vector(keys[1])?,vector(keys[2])?);
    let norm = |[x,y,z]: [f64;3]| x.hypot(y).hypot(z);
    let magnitude = norm(direction);
    if magnitude == 0.0
    {
        return Err(Error::Geometry("바깥 방향은 영벡터일 수 없습니다."));
    }
    let unit = direction.map(|component| component / magnitude);
    let delta: [f64;3] = std::array::from_fn(|i| stop[i] - start[i]);
    let distance = delta.iter().zip(unit).map(|(value,axis)| value * axis).sum::<f64>();
    let transverse = norm(std::array::from_fn(|i| delta[i] - distance * unit[i]));
    if transverse > 1e-9 * distance.abs().max(1.0)
    {
        return Err(Error::Geometry("새 기준면의 점은 같은 정합 선로 축 위에 있어야 합니다."));
    }
    Ok(distance)
}

fn authored_text(value: &Value, limit: usize) -> Result<()>
{
    let accepted = value.as_str().is_some_and(|value| !value.trim().is_empty()
        && value.chars().count() <= limit && !value.chars().any(|ch| ch < ' '));
    if !accepted
    {
        return Err(Error::Schema("제어 문자 없는 기준면 이름과 분산 출처가 필요합니다."));
    }
    Ok(())
}

fn finite(value: &Value) -> Result<f64>
{
    value.as_f64().filter(|value| value.is_finite()).ok_or(Error::Schema("정합 선로의 유한 수치가 필요합니다."))
}

fn phasor(gain: f64, phase: f64) -> Complex
{
    let (sine,cosine) = phase.sin_cos();
    multiply_real([cosine,sine],gain.exp())
}

fn centered_remainder(value: f64, unit: f64) -> f64
{
    let remainder = value % unit;
    if remainder.abs() > unit * 0.5
    {
        return remainder - unit.copysign(remainder);
    }
    remainder
}

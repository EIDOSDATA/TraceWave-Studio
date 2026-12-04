//! @brief 텍스트 교환 자료의 원문 한도, 단위와 복소 표본을 공통 검증한다.

use super::{Candidate, Problem};
use crate::canonical::sha256;
use serde_json::{Value, json};

pub(super) const MAX_PORTS: usize = 12;
pub(super) const MAX_SAMPLES: usize = 1001;
pub(super) type Matrix = Vec<Vec<[f64; 2]>>;

#[derive(Clone, Copy)]
pub(super) enum ComplexFormat
{
    Ri,
    Ma,
    Db,
}

impl ComplexFormat
{
    pub(super) fn symbol(self) -> &'static str
    {
        match self {Self::Ri => "RI", Self::Ma => "MA", Self::Db => "DB"}
    }
}

pub(super) struct TextSource<'a>
{
    pub lines: Vec<(usize, &'a str)>,
    pub metadata: Value,
}

impl<'a> TextSource<'a>
{
    /// @brief UTF-8과 BOM, 물리 행 상한을 검사하고 원문 바이트 식별자를 만든다.
    pub(super) fn read(raw: &'a [u8]) -> Candidate<Self>
    {
        let bom = raw.starts_with(b"\xef\xbb\xbf");
        let text = std::str::from_utf8(if bom {&raw[3..]} else {raw})
            .map_err(|_| Problem::new("E_SCHEMA", "UTF-8로 읽을 수 없는 파일입니다.", "file"))?;
        if text.bytes().any(|byte| byte == 127 || (byte < 32 && !matches!(byte, b'\t' | b'\r' | b'\n')))
        {
            return Err(Problem::new("E_SCHEMA", "파일에 지원하지 않는 제어 문자가 있습니다.", "file"));
        }
        let mut lines = Vec::new();
        let mut remaining = text;
        while !remaining.is_empty()
        {
            let number = lines.len() + 1;
            if number > 100_000
            {
                return Err(Problem::new("E_RESOURCE", "파일의 물리 행 상한을 초과했습니다.", "file"));
            }
            let end = remaining.find(['\r','\n']).unwrap_or(remaining.len());
            let line = &remaining[..end];
            if line.chars().count() > 8192
            {
                return Err(Problem::new("E_RESOURCE", "한 행의 4096문자 상한을 초과했습니다.", "file").at(number));
            }
            lines.push((number,line));
            let newline = &remaining[end..];
            remaining = newline.strip_prefix("\r\n").or_else(|| newline.strip_prefix(['\r','\n'])).unwrap_or("");
        }
        Ok(Self {lines,metadata:json!({"encoding":"utf-8","bom":bom,"source_bytes":raw.len(),"source_sha256":sha256(raw)})})
    }
}

/// @brief 포트 ID를 할당하기 전 복소 표와 원문에서 해석한 조건을 구성한다.
pub(super) fn dataset(
    kind: &str, unit: &str, frequencies: Vec<f64>, matrices: Vec<Matrix>, reference: Option<&[Value]>,
    metadata: Value, single_ended: bool,
) -> Candidate<Value>
{
    if !(1..=MAX_SAMPLES).contains(&frequencies.len())
    {
        return Err(Problem::new("E_RESOURCE", "네트워크 표본은 1~1001개여야 합니다.", "file"));
    }
    let count = frequencies.len();
    let ports = matrices[0].len();
    let z0 = reference.map(|ports| vec![ports.iter().map(|value| [value.clone(),json!(0.0)]).collect::<Vec<_>>(); count]);
    let mode = if single_ended {"single_ended"} else {"unknown"};
    Ok(json!({"schema":"rfad.network-data/0.1","parameter_kind":kind,"unit":unit,"frequency_hz":frequencies,
        "port_ids":[],"port_names":vec![Value::Null; ports],"values_ri":matrices,
        "valid_mask":vec![vec![vec![true; ports]; ports]; count],"sample_status":vec![vec![vec!["valid"; ports]; ports]; count],
        "z0_ohm":z0,"wave_definition":"unknown","phasor_convention":"unknown","reference_planes":vec![Value::Null; ports],
        "port_modes":vec![mode; ports],"current_orientation":vec!["unknown"; ports],"sample_origin":vec!["imported"; count],
        "provenance":{"file_interpretation":metadata},"conditions":null,"source_refs":[]}))
}

pub(super) fn frequency_scale(unit: &str) -> Option<f64>
{
    match unit.to_ascii_lowercase().as_str()
    {
        "hz" => Some(1.0),
        "khz" => Some(1e3),
        "mhz" => Some(1e6),
        "ghz" => Some(1e9),
        _ => None,
    }
}

pub(super) fn frequency(token: &str, scale: f64, previous: Option<f64>, line: usize) -> Candidate<f64>
{
    let hz = number(token, line)? * scale;
    if !hz.is_finite()
    {
        return Err(file_error("E_RESOURCE", "주파수 환산 결과가 표현 범위를 벗어났습니다.", line));
    }
    if hz < 0.0 || previous.is_some_and(|last| hz <= last)
    {
        return Err(file_error("E_SCHEMA", "주파수는 0 이상이며 중복 없이 증가해야 합니다. 정렬/중복 제거는 자동 수행하지 않습니다.", line));
    }
    Ok(hz)
}

pub(super) fn number(token: &str, line: usize) -> Candidate<f64>
{
    let mantissa = token.split(['e','E']).next().unwrap_or_default();
    let decimal = mantissa.trim_start_matches(['+','-']);
    if token.len() > 128 || !decimal.bytes().any(|value| value.is_ascii_digit())
        || !decimal.bytes().all(|value| value.is_ascii_digit() || value == b'.')
    {
        return Err(file_error("E_SCHEMA", "유한 십진수 또는 E 지수 표기가 필요합니다.", line));
    }
    let value = token.parse::<f64>().map_err(|_| file_error("E_SCHEMA", "유한 십진수 또는 E 지수 표기가 필요합니다.", line))?;
    if !value.is_finite() || (value == 0.0 && decimal.bytes().any(|digit| matches!(digit, b'1'..=b'9')))
    {
        return Err(file_error("E_RESOURCE", "숫자가 float64 표현 범위를 벗어납니다.", line));
    }
    Ok(value)
}

pub(super) fn complex_pair([first,second]: [&str; 2], format: ComplexFormat, line: usize) -> Candidate<[f64; 2]>
{
    let first = number(first, line)?;
    let second = number(second, line)?;
    let amplitude = match format
    {
        ComplexFormat::Ri => return Ok([first,second]),
        ComplexFormat::Ma if first < 0.0 => return Err(file_error("E_SCHEMA", "크기는 0 이상이어야 합니다.", line)),
        ComplexFormat::Ma => first,
        ComplexFormat::Db => 10.0_f64.powf(first / 20.0),
    };
    if !amplitude.is_finite() || (matches!(format, ComplexFormat::Db) && amplitude == 0.0)
    {
        return Err(file_error("E_RESOURCE", "dB 변환 결과가 표현 범위를 벗어났습니다.", line));
    }
    let remainder = second % 360.0;
    let angle = if remainder.abs() > 180.0 || (remainder.abs() == 180.0 && (second % 720.0).abs() > 360.0)
    {
        remainder - 360.0 * remainder.signum()
    }
    else
    {
        remainder
    };
    let (sin, cos) = angle.to_radians().sin_cos();
    Ok([amplitude * cos, amplitude * sin])
}

pub(super) fn file_error(code: &'static str, message: &'static str, line: usize) -> Problem
{
    Problem::new(code, message, "file").at(line)
}

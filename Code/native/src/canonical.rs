//! @brief rfad.canonical/1.0의 JSON 바이트와 SHA-256을 생성한다.

use crate::{Error, Result};
use serde_json::{Number, Value};
use sha2::{Digest, Sha256};

const MAX_DEPTH: usize = 64;
const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

/// @brief 객체 키를 정렬하고 원본 문자열과 숫자 타입을 보존한다.
pub fn canonical_bytes(value: &Value) -> Result<Vec<u8>>
{
    let mut output = Vec::new();
    encode(value, 0, &mut output, false)?;
    Ok(output)
}

/// @brief 공개 카탈로그 JSON에서는 원문의 부호 있는 실수 영을 유지한다.
pub(crate) fn catalog_bytes(value: &Value) -> Result<Vec<u8>>
{
    let mut output = Vec::new();
    encode(value, 0, &mut output, true)?;
    Ok(output)
}

/// @brief 정규화 버전으로 구분한 원본 내용 해시를 반환한다.
pub fn canonical_hash(value: &Value) -> Result<String>
{
    let mut digest = Sha256::new();
    digest.update(b"rfad.canonical/1.0\n");
    digest.update(canonical_bytes(value)?);
    Ok(format!("{:x}", digest.finalize()))
}

/// @brief 파일 참조에는 접두어 없이 원본 바이트의 해시를 사용한다.
pub(crate) fn sha256(raw: &[u8]) -> String
{
    format!("{:x}", Sha256::digest(raw))
}

fn encode(value: &Value, depth: usize, output: &mut Vec<u8>, signed_zero: bool) -> Result<()>
{
    if depth > MAX_DEPTH
    {
        return Err(Error::Schema("정규 JSON의 최대 깊이를 초과했습니다."));
    }
    match value
    {
        Value::Array(items) =>
        {
            output.push(b'[');
            for (index, item) in items.iter().enumerate()
            {
                if index > 0
                {
                    output.push(b',');
                }
                encode(item, depth + 1, output, signed_zero)?;
            }
            output.push(b']');
        }
        Value::Object(object) =>
        {
            let mut keys: Vec<_> = object.keys().collect();
            keys.sort_unstable();
            output.push(b'{');
            for (index, key) in keys.into_iter().enumerate()
            {
                if index > 0
                {
                    output.push(b',');
                }
                serde_json::to_writer(&mut *output, key)?;
                output.push(b':');
                encode(&object[key], depth + 1, output, signed_zero)?;
            }
            output.push(b'}');
        }
        Value::Number(number) => output.extend(encode_number(number, signed_zero)?.as_bytes()),
        _ => serde_json::to_writer(output, value)?,
    }
    Ok(())
}

fn encode_number(number: &Number, signed_zero: bool) -> Result<String>
{
    if !number.is_f64()
    {
        let magnitude = number
            .as_i64()
            .map(i64::unsigned_abs)
            .or_else(|| number.as_u64());
        if magnitude.is_none_or(|value| value > MAX_SAFE_INTEGER)
        {
            return Err(Error::Schema("정수가 53비트 안전 범위를 벗어났습니다."));
        }
        return Ok(number.to_string());
    }
    let float = number
        .as_f64()
        .ok_or(Error::Schema("유효한 실수가 필요합니다."))?;
    if float == 0.0
    {
        return Ok(if signed_zero && float.is_sign_negative() {"-0.0"} else {"0.0"}.to_owned());
    }
    let mut buffer = ryu::Buffer::new();
    let raw = buffer.format_finite(float);
    let (negative, unsigned) = match raw.strip_prefix('-')
    {
        Some(unsigned) => ("-", unsigned),
        None => ("", raw),
    };
    let (mantissa, exponent) = match unsigned.split_once('e')
    {
        Some((mantissa, exponent)) => (
            mantissa,
            exponent
                .parse::<i32>()
                .map_err(|_| Error::Schema("유효한 10진 지수가 필요합니다."))?,
        ),
        None => (unsigned, 0),
    };
    let decimal = mantissa.find('.').unwrap_or(mantissa.len()) as i32;
    let digits = mantissa.replace('.', "");
    let significant = digits.trim_start_matches('0');
    let exponent = decimal + exponent - (digits.len() - significant.len()) as i32 - 1;
    if (-4..16).contains(&exponent)
    {
        return Ok(raw.to_owned());
    }
    let digits = significant.trim_end_matches('0');
    let (first, rest) = digits.split_at(1);
    let dot = if rest.is_empty() { "" } else { "." };
    Ok(format!("{negative}{first}{dot}{rest}e{exponent:+03}"))
}

//! @brief 복소 네트워크의 실수 기준 조건과 공통 스칼라 연산을 정의한다.

use crate::{Error, Result};
use serde_json::Value;

pub(super) mod matrix;

pub(super) type Complex = [f64; 2];
pub(super) const ONE: Complex = [1.0, 0.0];
pub(super) const CONDITION_LIMIT: f64 = 1e9;
pub(super) const RESIDUAL_LIMIT: f64 = 1e-8;
pub(super) const MINIMUM_SINGULAR: f64 = 1e-12;

pub(super) fn require_basis(dataset: &Value) -> Result<()>
{
    require_basis_for(dataset, |mode| mode == "single_ended")
}

/// @brief 호출 연산의 포트 모드 허용 범위와 공통 파·전류·기준면 규약을 확인한다.
pub(super) fn require_basis_for(dataset: &Value, accepts: impl Fn(&Value) -> bool) -> Result<()>
{
    if dataset["wave_definition"] == "unknown" || !array(&dataset["port_modes"])?.iter().all(accepts)
    {
        return Err(Error::Unsupported("파 정의와 단일종단 포트 모드를 명시하십시오."));
    }
    if array(&dataset["current_orientation"])?.iter().any(|orientation| orientation != "into_dut")
    {
        return Err(Error::Unsupported("DUT 안쪽을 향하는 전류 규약을 명시하십시오."));
    }
    if array(&dataset["reference_planes"])?.iter().any(Value::is_null)
    {
        return Err(Error::Conflict("기준면이 미정입니다. 조건을 명시적으로 확인하십시오."));
    }
    Ok(())
}

pub(super) fn is_named_mode(value: &Value) -> bool
{
    value.as_str().and_then(|mode| mode.strip_prefix("mode:")).is_some_and(|name| {
        (1..=64).contains(&name.chars().count()) && name == name.trim()
            && !name.chars().any(|ch| ch.is_control() || "|()".contains(ch))
    })
}

pub(super) fn real_references(row: &Value) -> Result<Vec<f64>>
{
    if row.is_null()
    {
        return Err(Error::Conflict("기준 임피던스가 미정입니다."));
    }
    array(row)?.iter().map(|pair| {
        if pair.is_null()
        {
            return Err(Error::Conflict("기준 임피던스가 미정입니다."));
        }
        let real = number(&pair[0])?;
        if real <= 0.0 || number(&pair[1])? != 0.0
        {
            return Err(Error::Unsupported("현재 변환은 양의 실수 기준 임피던스를 지원합니다."));
        }
        Ok(real)
    }).collect()
}

pub(super) fn magnitude([real,imag]: Complex) -> f64
{
    real.hypot(imag)
}

pub(super) fn add(a: Complex, b: Complex) -> Complex
{
    [a[0]+b[0],a[1]+b[1]]
}

pub(super) fn subtract(a: Complex, b: Complex) -> Complex
{
    [a[0]-b[0],a[1]-b[1]]
}

pub(super) fn product([ar,ai]: Complex, [br,bi]: Complex) -> Complex
{
    [ar*br-ai*bi,ar*bi+ai*br]
}

pub(super) fn multiply_real([real,imag]: Complex, factor: f64) -> Complex
{
    [real*factor,imag*factor]
}

pub(super) fn divide_real([real,imag]: Complex, divisor: f64) -> Complex
{
    [real/divisor,imag/divisor]
}

/// @brief 분모 성분을 먼저 스케일해 제곱 단계에서 불필요한 범위 초과를 방지한다.
pub(super) fn divide(a: Complex, b: Complex) -> Complex
{
    let scale = b[0].abs().max(b[1].abs());
    let [r,i] = divide_real(b,scale);
    divide_real(product(divide_real(a,scale),[r,-i]),r*r+i*i)
}

fn number(value: &Value) -> Result<f64>
{
    value.as_f64().filter(|number| number.is_finite()).ok_or(Error::Integrity("정렬 자료의 수치는 유한해야 합니다."))
}

fn array(value: &Value) -> Result<&[Value]>
{
    value.as_array().map(Vec::as_slice).ok_or(Error::Integrity("정렬 자료의 축 또는 원래 조건을 찾을 수 없습니다."))
}

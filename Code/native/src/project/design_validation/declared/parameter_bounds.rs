//! @brief 설계 검사와 수치 연구에서 같은 물리 차원과 원래 SI 값으로 매개변수 한계를 비교한다.

use super::Status;
use crate::project::network_import::quantity::unit_scale;
use crate::{Error, Result};
use serde_json::Value;

/// @brief 판정할 원본과 화면용 수량을 분리한다.
pub(in crate::project) struct ParameterValue<'a>
{
    dimension: &'a str,
    scale: f64,
    original: Option<f64>,
    pub unit: &'a str,
    pub measured: Option<f64>,
}

impl<'a> ParameterValue<'a>
{
    /// @brief 길이는 공통 mm, 그 외 차원은 매개변수의 표시 단위를 쓴다.
    pub(in crate::project) fn read(quantity: &'a Value) -> Result<Self>
    {
        let dimension = quantity["dimension"].as_str().ok_or(Error::Integrity("범위 수량의 차원이 없습니다."))?;
        let unit = if dimension == "length"
        {
            "mm"
        }
        else
        {
            quantity["display_unit"].as_str().ok_or(Error::Integrity("범위 수량의 표시 단위가 없습니다."))?
        };
        let scale = unit_scale(unit, dimension).ok_or(Error::Integrity("범위 수량의 단위가 유효하지 않습니다."))?;
        let original = quantity["value_si"].as_f64();
        let measured = original.map(|v| v / scale).filter(|v| v.is_finite());
        Ok(Self { dimension, scale, original, unit, measured })
    }

    /// @brief 표시값이 같아도 SI 값이 다를 수 있으므로 표시 반올림이나 허용차를 판정에 사용하지 않는다.
    pub(in crate::project) fn compare(&self, raw: &Value, maximum: bool) -> Result<(Status, &'static str, Option<f64>)>
    {
        if raw["dimension"] != self.dimension
            || raw["display_unit"].as_str().and_then(|unit| unit_scale(unit, self.dimension)).is_none()
        {
            return Err(Error::Integrity("매개변수와 한계의 차원 또는 단위가 다릅니다."));
        }
        let bound = raw["value_si"].as_f64();
        let limit = bound.map(|v| v / self.scale).filter(|v| v.is_finite());
        let (status, message) = if raw["status"] == "not_applicable"
        {
            (Status::NotApplicable, "명시적으로 적용하지 않는 제약입니다.")
        }
        else if let Some((actual, threshold)) = self.original.zip(bound)
            && self.measured.is_some() && limit.is_some()
        {
            if (maximum && actual > threshold) || (!maximum && actual < threshold)
            {
                (Status::Failed, "선언한 강제 한계를 위반합니다.")
            }
            else
            {
                (Status::Passed, "선언한 한계를 만족합니다.")
            }
        }
        else
        {
            (Status::NotEvaluated, "필요한 한계 또는 측정 치수가 미정/미지원입니다.")
        };
        Ok((status, message, limit))
    }
}

//! @brief 단위 입사 전력을 기준으로 저장한 전력 비율과 결합 S11의 일치 여부를 확인한다.

use serde_json::Value;

/// @brief 이상 RLC 계산의 수동 전력 판정과 같은 허용차이다.
const POWER_TOLERANCE: f64 = 1e-8;

/// @brief 미평가를 0으로 해석하지 않고 유효한 표본에만 전력 보존과 반사율을 대조한다.
pub(super) fn matches(sample: &Value, row: &Value) -> bool
{
    let budget = &row["power_budget"];
    if row["status"] != "valid"
    {
        return budget.is_null();
    }
    let fields = ["before_load_fraction", "after_load_fraction", "after_reflected_fraction", "ideal_circuit_loss_fraction"];
    if budget["status"] == "active_or_unresolved"
    {
        return fields.iter().all(|field| budget.get(*field).is_some_and(Value::is_null));
    }
    let [Some(_), Some(load), Some(reflected), Some(loss)] = fields.map(|field|
    {
        budget[field].as_f64().filter(|value| (0.0..=1.0).contains(value))
    }) else
    {
        return false;
    };
    let (Some(real), Some(imaginary)) = (sample[0].as_f64(), sample[1].as_f64()) else
    {
        return false;
    };
    let magnitude = real.hypot(imaginary);
    budget["status"] == "valid" && magnitude <= 1.0 + POWER_TOLERANCE
        && (reflected - (magnitude * magnitude).min(1.0)).abs() <= POWER_TOLERANCE
        && (load + reflected + loss - 1.0).abs() <= POWER_TOLERANCE
}

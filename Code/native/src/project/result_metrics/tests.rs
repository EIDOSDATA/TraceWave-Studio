//! @brief 시안 39의 원래 펄스 전력, 주파수별 효율 분모와 미기록 상태를 검증한다.

use super::*;
use crate::solver::RadiationFrame;

mod range;

/// @brief 전력 표에 필요한 합성 관측 하나를 만들고 미기록 독립 손실은 채우지 않는다.
fn frame(frequency_hz: f64, incident: f64, accepted: f64, radiated: f64) -> RadiationFrame
{
    let status = if radiated > accepted || accepted > incident
    {
        "requires_review"
    }
    else
    {
        "nonnegative_loss"
    };
    RadiationFrame
    {
        frequency_hz,
        power_norm:Vec::new(),
        normalized:Vec::new(),
        electric:[Vec::new(),Vec::new()],
        metrics:json!({
            "incident_power_w_s2":incident,"accepted_power_w_s2":accepted,"radiated_power_w_s2":radiated,
            "radiation_efficiency":radiated / accepted,"power_balance_status":status
        }),
    }
}

/// @brief 포트 전용 결과와 기록한 주파수의 방사 결과에 같은 고정 원본을 사용한다.
fn report(frames: Vec<RadiationFrame>) -> Result<Value>
{
    let radiation = if frames.is_empty()
    {
        None
    }
    else
    {
        let observations = RadiationObservations {theta_deg:Vec::new(), phi_deg:Vec::new(), radius_m:1.0, frames};
        Some((observations, json!({"path":"합성/NF2FF.h5"})))
    };
    view(&json!({"kind":"solver"}), &json!({"port":"P1"}), json!({}), &json!("x=5.0 mm"), radiation)
}

/// @brief 표의 표시 순서와 무관하게 실제 주파수와 항목으로 한 셀을 찾는다.
fn cell<'a>(result: &'a Value, frequency_hz: f64, key: &str) -> &'a Value
{
    result["table_rows"].as_array().unwrap().iter()
        .find(|row| row["frequency_hz"] == frequency_hz && row["key"] == key)
        .expect("해당 관측 주파수의 전력 항목이 필요합니다.")
}

/// @brief 검증 기록 436의 2.5 GHz 표시값에서 수용·입사 분모와 표의 백분율을 독립적으로 확인한다.
#[test]
fn recorded_pulse_power_keeps_distinct_denominators_and_missing_losses() -> Result<()>
{
    let hz = 2.5e9;
    let result = report(vec![frame(hz, 3.42671782e-28, 3.67774695e-30, 1.68844173e-30)])?;
    let row = &result["rows"][0];
    assert_eq!(row["power_unit"], "W*s^2");
    assert_eq!(row["source_refs"], result["source_refs"]);
    assert!(row["absolute_power_w"].is_null());
    assert!((row["reflected"].as_f64().unwrap() - 3.38994035e-28).abs() < 1e-37);
    let radiation = cell(&result, hz, "radiation_efficiency");
    let total = cell(&result, hz, "total_efficiency");
    assert_eq!(radiation["denominator"], "accepted");
    assert_eq!(total["denominator"], "incident");
    assert_eq!(radiation["unit"], "%");
    assert_eq!(total["unit"], "%");
    assert!((radiation["value"].as_f64().unwrap() - 45.90967658).abs() < 1e-8);
    assert!((total["value"].as_f64().unwrap() - 0.49272856).abs() < 1e-8);
    assert_eq!(row["independent_losses"], json!([]));
    for key in ["residual", "relative_residual"]
    {
        assert!(row[key].is_null());
        assert_eq!(cell(&result, hz, key)["state"], "not_recorded");
    }
    assert_eq!(result["physics_validated"], false);
    Ok(())
}

/// @brief 전력 순서가 뒤집힌 관측의 음수 반사와 100% 초과 효율을 자르지 않는다.
#[test]
fn review_keeps_signed_reflection_and_excess_efficiency() -> Result<()>
{
    let result = report(vec![frame(2.8e9, 1.0, 1.25, 1.5)])?;
    assert_eq!(result["rows"][0]["power_order_status"], "requires_review");
    assert_eq!(cell(&result, 2.8e9, "reflected")["value"], -0.25);
    assert_eq!(cell(&result, 2.8e9, "radiation_efficiency")["value"], 120.0);
    assert_eq!(cell(&result, 2.8e9, "total_efficiency")["value"], 150.0);
    Ok(())
}

/// @brief NF2FF가 없는 포트 전용 원본에서는 S11로 효율이나 잔차를 추정하지 않는다.
#[test]
fn a_port_only_result_has_no_power_rows() -> Result<()>
{
    let result = report(Vec::new())?;
    assert_eq!(result["status"], "unavailable");
    assert_eq!(result["rows"], json!([]));
    assert_eq!(result["table_rows"], json!([]));
    assert_eq!(result["interpolation"], "none");
    Ok(())
}

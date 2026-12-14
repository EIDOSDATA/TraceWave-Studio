//! @brief 설치 비교의 주파수 일치, 출처와 전력 분모를 대조한다.

use super::*;
use crate::solver::{RadiationFrame, RadiationObservations};

mod recorded;

/// @brief 다른 표본으로 대체할 수 없는 1포트의 원래 회로망을 만든다.
fn network(pair: [f64; 2]) -> Value
{
    json!({
        "schema":"rfad.network-data/0.1", "parameter_kind":"S", "unit":"1",
        "frequency_hz":[2.8e9], "port_ids":["9e011e3c-2996-4c30-a335-e02c941f7338"],
        "port_names":["P1"], "reference_planes":["급전면"], "values_ri":[[[pair]]],
        "valid_mask":[[[true]]], "sample_status":[[["valid"]]], "sample_origin":["computed"],
        "z0_ohm":[[[50., 0.]]], "wave_definition":"power", "phasor_convention":"exp(+j*omega*t)",
        "port_modes":["single_ended"], "current_orientation":["into_dut"]
    })
}

/// @brief 수용 전력과 입사 전력이 다르고 각도 간격이 불균일한 비교 자료를 만든다.
fn evidence() -> RadiationEvidence
{
    let frame = |frequency_hz| RadiationFrame
    {
        frequency_hz,
        power_norm: Vec::new(),
        normalized: Vec::new(),
        electric: [Vec::new(), Vec::new()],
        metrics: json!({
            "incident_power_w_s2":4., "accepted_power_w_s2":2., "radiated_power_w_s2":1.,
            "radiation_efficiency":0.5, "power_balance_status":"nonnegative_loss"
        }),
    };
    RadiationEvidence
    {
        observations: RadiationObservations
        {
            theta_deg: vec![0., 60., 180.],
            phi_deg: vec![0., 90.],
            radius_m: 1.,
            frames: vec![frame(2.8e9), frame(2.8e9 + 1.)],
        },
        reference: json!({"uri":"NF2FF.h5"}),
        recording: json!({"center_m":[0.015, 0.005, 0.0005]}),
    }
}

/// @brief 두 기록 사이가 1 Hz여도 첫 기록의 S11을 다음 행에 넣지 않는다.
#[test]
fn exact_s11_preserves_the_grid_and_both_power_denominators() -> Result<()>
{
    let source = json!({"kind":"solver"});
    let pin = json!({"identity_hash":"원본"});
    let data = observation_view(&source, &pin, json!({}), &network([0.3, -0.4]), Some(evidence()))?;
    assert_eq!(data["source"], source);
    assert_eq!(data["pin"], pin);
    assert_eq!(data["center_m"], json!([0.015, 0.005, 0.0005]));
    assert_eq!(data["radius_m"], 1.);
    assert_eq!(data["theta_deg"], json!([0., 60., 180.]));
    assert_eq!(data["phi_deg"], json!([0., 90.]));
    assert_eq!(data["frequency_hz"], json!([2.8e9, 2.8e9 + 1.]));
    assert_eq!(data["power_unit"], "W*s^2");
    assert_eq!(data["interpolation"], "none");
    assert_eq!(data["physics_validated"], false);
    let first = &data["rows"][0];
    assert_eq!(first["s11"]["real"], 0.3);
    assert_eq!(first["s11"]["imag"], -0.4);
    assert_eq!(first["s11"]["vswr"], 3.);
    assert_eq!(first["s11"]["vswr_state"], "finite");
    assert!(first["s11_reason"].is_null());
    let next = &data["rows"][1];
    assert!(next["s11"].is_null());
    assert!(next["s11_reason"].is_string());
    assert_eq!(next["reflected"], 2.);
    assert_eq!(next["radiation_efficiency"], 0.5);
    assert_eq!(next["total_efficiency"], 0.25);
    Ok(())
}

/// @brief 완전 반사, 능동 표본과 미기록 상태에 유한한 정재파비를 부여하지 않는다.
#[test]
fn undefined_vswr_is_distinct_from_missing_or_interpolated_network_data() -> Result<()>
{
    let mut row = json!({"frequency_hz":2.8e9});
    for (real, state) in [(1., "positive_infinity"), (1.25, "undefined_active")]
    {
        attach_s11(&mut row, &NetworkPage::decode(&network([real, 0.]))?)?;
        assert_eq!(row["s11"]["real"], real);
        assert_eq!(row["s11"]["vswr_state"], state);
        assert!(row["s11"]["vswr"].is_null());
    }
    let mut missing = network([0., 0.]);
    missing["valid_mask"][0][0][0] = json!(false);
    missing["sample_status"][0][0][0] = json!("missing");
    attach_s11(&mut row, &NetworkPage::decode(&missing)?)?;
    assert_eq!(row["s11"]["valid"], false);
    assert_eq!(row["s11"]["vswr_state"], "missing");
    assert!(row["s11_reason"].is_string());
    let mut interpolated = network([0.1, 0.1]);
    interpolated["sample_origin"][0] = json!("interpolated");
    attach_s11(&mut row, &NetworkPage::decode(&interpolated)?)?;
    assert!(row["s11"].is_null());
    assert!(row["s11_reason"].is_string());
    Ok(())
}

/// @brief 원거리장을 기록하지 않은 계산과 봉인한 중심 좌표가 손상된 계산을 구분한다.
#[test]
fn missing_radiation_and_corrupt_center_are_not_the_same() -> Result<()>
{
    let dataset = network([0.3, 0.4]);
    let read = |evidence| observation_view(&json!({"kind":"solver"}), &json!({}), json!({}), &dataset, evidence);
    let absent = read(None)?;
    assert_eq!(absent["status"], "unavailable");
    assert_eq!(absent["rows"], json!([]));
    assert!(absent["warnings"][0].is_string());
    assert!(absent["center_m"].is_null());
    assert!(absent["radius_m"].is_null());
    let mut corrupt = evidence();
    corrupt.recording["center_m"] = json!([0., 0.]);
    assert!(matches!(read(Some(corrupt)), Err(Error::Integrity(_))));
    Ok(())
}

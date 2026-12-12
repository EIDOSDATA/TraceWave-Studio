//! @brief RO4350B 보존 자료의 최초 기준과 마지막 국부 손실 차이를 검증한다.

use serde_json::Value;

/// @brief 고정 사례의 반복 종료가 최초 2% 기준의 수렴 성립으로 바뀌지 않도록 한다.
#[test]
fn historical_loss_study_retains_initial_threshold_and_evidence()
{
    let raw = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../runtime_profiles/ro4350b-loss-refinement.json"));
    let record: Value = serde_json::from_str(raw).unwrap();
    let deep = &record["deep_local_study"];
    assert_eq!(deep["report"]["sha256"], "b2a8b0967a73811a6414d9fd6de07761f3cc2bb5c560b28083100db23420275d");
    let saved = &deep["assessment"];
    let profile = &saved["profile"];
    assert_eq!(*profile, record["acceptance_profile"]);
    assert_eq!(*profile, deep["study"]["acceptance_profile"]);
    assert_eq!(profile["minimum_levels"], 3);
    assert_eq!(profile["max_relative_delta"].as_f64(), Some(0.02));
    assert_eq!(profile["absolute_fraction_floor"].as_f64(), Some(1e-5));
    let levels = deep["study"]["cases"].as_array().unwrap();
    assert_eq!(levels.len(), 3);
    for (index, case) in levels.iter().enumerate()
    {
        assert_eq!(case["settings"]["feature_subdivisions"], 6 + index);
        assert_eq!(case["settings"]["grid_mm"].as_f64(), Some(0.40));
    }
    assert_eq!(saved["minimum_levels_met"], true);
    assert_eq!(saved["status"], "not_established");
    let pairs = saved["comparisons"].as_array().unwrap();
    assert_eq!(pairs.len(), 2);
    let rows = pairs[1]["components"].as_array().unwrap();
    let point = rows.iter().find(|row|
    {
        row["component"] == "sheet_components:4ae807f7-0e5f-43f6-a7b2-c4203bb80fb4"
            && row["frequency_hz"].as_f64() == Some(2.4835e9)
    }).unwrap();
    let left = point["left_fraction"].as_f64().unwrap();
    let right = point["right_fraction"].as_f64().unwrap();
    let delta = (left - right).abs();
    let relative = delta / left.abs().max(right.abs());
    assert!((relative - point["relative_delta"].as_f64().unwrap()).abs() < 1e-14);
    assert_eq!(format!("{:.6}", relative * 100.), "2.788446");
    assert!(delta > point["allowed_fraction_delta"].as_f64().unwrap());
    assert_eq!(point["status"], "not_established");
    for key in ["physics_validated", "fabrication_validated", "measurement_validated"]
    {
        assert_eq!(record[key], false);
        assert_eq!(saved[key], false);
    }
}

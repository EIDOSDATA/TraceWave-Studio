//! @brief 시안 35의 저장 허용값과 같은 주파수의 직접 표본으로 인접 격자를 비교한다.

use super::*;

mod shift;

/// @brief 주어진 반사계수 허수 성분과 50 Ω 기준으로 합성 포트의 표본을 만든다.
fn samples(axis: &[f64], imaginary: &[f64]) -> StudySamples
{
    assert_eq!(axis.len(), imaginary.len());
    let mut samples = Vec::new();
    let mut impedance = Vec::new();
    for (&frequency_hz, &im) in axis.iter().zip(imaginary)
    {
        let value = [0.0,im];
        let [real,imag] = reflection_impedance(value, 50.0);
        impedance.push([real.unwrap(),imag.unwrap()]);
        samples.push(ReflectionSample {frequency_hz, value:Some(value), status:"valid".to_owned()});
    }
    StudySamples
    {
        reflection:Reflection {port_id:Uuid::nil(), reference_plane:Some("급전".to_owned()), samples},
        impedance,
        source_assessment:json!({"status":"computed_unvalidated","physics_validated":false}),
        radiation:None,
    }
}

/// @brief 포트의 복소 차이 한도와 공진 이동 한도는 별도로 고정한다.
fn profile(max_delta: f64) -> Value
{
    json!({
        "id":"project-mesh-initial/0.1","minimum_levels":3,
        "max_s11_complex_delta":max_delta,"max_resonance_relative_shift":0.01
    })
}

/// @brief 기록 444의 두 최대 차이를 합성 표본에 넣어 0.000001의 원래 기준과 주파수별 판정을 대조한다.
#[test]
fn original_complex_tolerance_survives_two_failed_comparisons() -> Result<()>
{
    let axis = [1.0e9,1.001e9,1.002e9];
    let comparison = profile(0.000001);
    let middle = samples(&axis, &[0.6,0.0,0.5]);
    let deltas = [0.04031756673380039,0.21929864127159066];
    let first = samples(&axis, &[0.6,deltas[0],0.5]);
    let last = samples(&axis, &[0.6,deltas[1],0.5]);
    for (left, right, delta) in [(&first,&middle,deltas[0]),(&middle,&last,deltas[1])]
    {
        let report = compare(left, right, &comparison, true)?;
        assert_eq!(report["status"], "failed");
        assert_eq!(report["acceptance_profile"], comparison);
        assert_eq!(report["resonance"]["status"], "passed");
        assert_eq!(report["metrics"]["max_s11_complex_delta"], delta);
        assert_eq!(report["metrics"]["worst_s11_frequency_hz"], axis[1]);
        assert_eq!(report["metrics"]["s11_db_undefined_pair_count"], 1);
        assert_eq!(report["frequency_rows"][1]["within_threshold"], false);
        assert_eq!(report["physics_validated"], false);
    }
    let exact = samples(&axis, &[0.6,0.000001,0.5]);
    let report = compare(&middle, &exact, &comparison, true)?;
    assert_eq!(report["frequency_rows"][1]["within_threshold"], true);
    assert_eq!(report["status"], "established");
    Ok(())
}

/// @brief 직접 기록한 주파수가 하나라도 다르면 인접한 표본으로 대체하지 않는다.
#[test]
fn a_different_recorded_frequency_is_not_interpolated()
{
    let left = samples(&[1e9,1.001e9,1.002e9], &[0.5,0.1,0.5]);
    let right = samples(&[1e9,1.001e9 + 1.0,1.002e9], &[0.5,0.1,0.5]);
    assert!(matches!(compare(&left, &right, &profile(0.02), false), Err(Error::Integrity(_))));
}

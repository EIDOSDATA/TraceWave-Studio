//! @brief 공진 이동의 허용 경계와 주파수 해상도 부족, 공진 후보가 모호한 경우를 구분한다.

use super::*;

/// @brief 양옆 구간 상한이 정확히 1%일 때 통과하고 1 Hz만 더 벌어지면 미확립으로 남는다.
#[test]
fn bracket_upper_bound_includes_the_exact_limit() -> Result<()>
{
    for (extra, status) in [(0.0,"established"),(1.0,"not_established")]
    {
        let data = samples(&[1e9,1.005e9,1.01e9 + extra], &[0.3,0.1,0.2]);
        let report = compare(&data, &data, &profile(0.02), false)?;
        assert_eq!(report["status"], status);
        assert_eq!(report["resonance"]["sampled_relative_shift"], 0.0);
        assert_eq!(report["resonance"]["bracket_max_relative_shift"], (10_000_000.0 + extra) / 1e9);
    }
    Ok(())
}

/// @brief 직접 표본 이동 1%는 허용하지만 구간 상한이 크면 미확립이며 1 Hz 초과 시 실패한다.
#[test]
fn sampled_shift_at_limit_is_not_a_failed_pair() -> Result<()>
{
    for (extra, status) in [(0.0,"not_established"),(1.0,"failed")]
    {
        let axis = [0.99e9,1e9,1.01e9 + extra,1.02e9];
        let coarse = samples(&axis, &[0.11,0.10,0.09,0.11]);
        let fine = samples(&axis, &[0.11,0.09,0.10,0.11]);
        let report = compare(&coarse, &fine, &profile(0.02), false)?;
        assert_eq!(report["complex_s11_passed"], true);
        assert_eq!(report["status"], status);
        assert_eq!(report["resonance"]["status"], status);
        assert_eq!(report["resonance"]["sampled_relative_shift"], (10_000_000.0 + extra) / 1e9);
        if extra == 0.0
        {
            assert_eq!(report["resonance"]["reason"], "frequency_resolution_cannot_bound_resonance_shift");
        }
    }
    Ok(())
}

/// @brief 경계 최솟값과 평탄부, 복수의 내부 최솟값을 실제 0% 이동으로 간주하지 않는다.
#[test]
fn ambiguous_minima_have_no_shift_measurement() -> Result<()>
{
    let axis = [1e9,1.001e9,1.002e9,1.003e9,1.004e9];
    for values in [
        [0.1,0.2,0.3,0.4,0.5],
        [0.5,0.2,0.2,0.4,0.5],
        [0.5,0.1,0.3,0.2,0.5],
    ]
    {
        let data = samples(&axis, &values);
        let report = compare(&data, &data, &profile(0.02), false)?;
        assert_eq!(report["status"], "not_established");
        assert!(report["resonance"]["sampled_relative_shift"].is_null());
        assert!(report["resonance"]["bracket_max_relative_shift"].is_null());
    }
    Ok(())
}

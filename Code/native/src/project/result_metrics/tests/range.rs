//! @brief 전력의 나눗셈과 백분율 표시가 표현 범위를 벗어나는 경우를 분리한다.

use super::*;

/// @brief 양수의 비가 0이나 무한대로 반올림되면 해당 관측의 총 효율만 미평가로 남긴다.
#[test]
fn ratio_range_errors_do_not_become_zero_or_affect_neighbours() -> Result<()>
{
    let result = report(vec![
        frame(2.5e9, 1e100, 1e-220, 1e-230),
        frame(2.8e9, 4.0, 2.0, 1.0),
        frame(3.5e9, 1e-100, 1e230, 1e220),
    ])?;
    for (index, hz, incident, radiated) in [(0_usize,2.5e9,1e100,1e-230),(2,3.5e9,1e-100,1e220)]
    {
        let row = &result["rows"][index];
        assert_eq!(row["incident"], incident);
        assert_eq!(row["radiated"], radiated);
        assert!(row["total_efficiency"].is_null());
        assert_eq!(row["total_efficiency_state"], "overflow");
        assert!(cell(&result, hz, "total_efficiency")["value"].is_null());
        assert_eq!(cell(&result, hz, "total_efficiency")["state"], "overflow");
        assert_eq!(cell(&result, hz, "radiation_efficiency")["state"], STATE);
        assert_eq!(cell(&result, hz, "residual")["state"], "not_recorded");
    }
    let unaffected = cell(&result, 2.8e9, "total_efficiency");
    assert_eq!(unaffected["state"], STATE);
    assert_eq!(unaffected["value"], 25.0);
    Ok(())
}

/// @brief 백분율 표시만 넘칠 때 원래 유한한 비율과 전력은 유지한다.
#[test]
fn percent_overflow_retains_the_finite_fraction() -> Result<()>
{
    let result = report(vec![frame(2.5e9, 1.0, 1e307, 1e307)])?;
    let row = &result["rows"][0];
    assert_eq!(row["total_efficiency"], 1e307);
    assert_eq!(row["total_efficiency_state"], STATE);
    assert_eq!(cell(&result, 2.5e9, "total_efficiency")["state"], "overflow");
    assert_eq!(cell(&result, 2.5e9, "radiation_efficiency")["value"], 100.0);
    Ok(())
}

/// @brief 목표 평가에서도 원래 0과 표현 가능한 최소 양수를 범위 이탈과 구분한다.
#[test]
fn target_ratio_distinguishes_zero_from_loss_of_range()
{
    let least = f64::from_bits(1);
    assert_eq!(efficiency::total(0.0, 1.0), Some(0.0));
    assert_eq!(efficiency::total(least, 1.0), Some(least));
    assert_eq!(efficiency::total(least, 2.0), None);
    assert_eq!(efficiency::total(1.0, 0.0), None);
}

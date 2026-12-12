//! @brief 군지연 계산에서 미소 위상차와 시간 규약, 미정 입력을 구분한다.

use super::*;
use super::super::markers::single;

/// @brief π의 반올림에 묻히는 미소 각도와 음의 실수 축 양쪽 이웃의 위상 변화를 복원한다.
#[test]
fn small_steps_retain_direction_for_both_time_conventions()
{
    for (first, second, step) in [
        ([1.0,0.0], [1.0,-1e-16], -1e-16),
        ([1.0,0.0], [1.0,-3e-16], -3e-16),
        ([-1.0,1e-16], [-1.0,-1e-16], 2e-16),
        ([1e200,0.0], [1e200,1e184], 1e-16),
        ([1e-200,0.0], [1e-200,1e-216], 1e-16),
    ]
    {
        let mut table = single(&[first,second]);
        let frequency = 1e9_f64;
        table.frequency_hz = vec![frequency,frequency.next_up()];
        let width = frequency.next_up() - frequency;
        for (convention, sign) in [("exp(+j*omega*t)", -1.0), ("exp(-j*omega*t)", 1.0)]
        {
            table.phasor_convention = convention.to_owned();
            let expected = sign * step / width * (1e9 / TAU);
            for index in 0..2
            {
                let (actual, status) = table.group_delay(index, 0, 0);
                assert_eq!(status, "finite");
                assert!((actual.unwrap() - expected).abs() < 1e-14, "{first:?}, {second:?}, {convention}");
            }
        }
    }
}

/// @brief 비균일 주파수의 이차 위상은 내부 표본의 양쪽 간격을 서로 다르게 반영한다.
#[test]
fn nonuniform_neighbors_preserve_the_derivative_across_pages()
{
    let offsets = [0.0,0.25,0.55];
    let samples = offsets.map(|x|
    {
        let angle = -TAU * x * x;
        [angle.cos(),angle.sin()]
    });
    let mut page = single(&samples);
    page.frequency_hz = offsets.map(|x| (2.0 + x) * 1e9).to_vec();
    for (index, expected) in [0.25,0.50,0.80].into_iter().enumerate()
    {
        let row = &page.page([0,0], index, 1).unwrap()["samples"][0];
        let marker = page.marker([0,0], page.frequency_hz[index]).unwrap();
        assert_eq!(*row, marker["point"]);
        assert!((row["group_delay_ns"].as_f64().unwrap() - expected).abs() < 1e-14);
    }
}

/// @brief 실제 0 ns와 인접 미정, 위상 미상, 180도 차이와 단일 표본을 구별한다.
#[test]
fn zero_delay_is_distinct_from_unknown_or_ambiguous_phase()
{
    let mut page = single(&[[1.0,0.0],[0.5,0.0],[0.25,0.0]]);
    assert_eq!(page.group_delay(1, 0, 0), (Some(0.0), "finite"));
    page.values_ri[0][0][0] = Some([-1.0,0.0]);
    assert_eq!(page.group_delay(1, 0, 0), (None, "ambiguous_phase_step"));
    page.values_ri[0][0][0] = Some([0.0,0.0]);
    assert_eq!(page.group_delay(1, 0, 0), (None, "phase_unavailable"));
    page.values_ri[0][0][0] = Some([1.0,0.0]);
    page.valid_mask[0][0][0] = false;
    assert_eq!(page.group_delay(1, 0, 0), (None, "phase_unavailable"));
    page.phasor_convention = "unknown".to_owned();
    assert_eq!(page.group_delay(1, 0, 0), (None, "unknown_phasor"));
    page.parameter_kind = "Z".to_owned();
    assert_eq!(page.group_delay(1, 0, 0), (None, "not_applicable"));
    assert_eq!(single(&[[1.0,0.0]]).group_delay(0, 0, 0), (None, "insufficient_samples"));
}

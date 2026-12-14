//! @brief 공통 표본과 비교 불가 사유를 원본 마커 및 두 궤적에서 교차 확인한다.

use super::ComplexComparison;
use crate::Error;
use crate::project::network_page::markers::single;
use serde_json::json;

/// @brief 최대 표본 수에서도 결측과 영 크기의 S는 비우고 단위원만 0 dB로 그린다.
#[test]
fn independent_curve_keeps_all_frequencies_and_breaks_at_invalid_magnitudes()
{
    let mut source = single(&[[1.0, 0.0]; 1001]);
    source.valid_mask[200][0][0] = false;
    source.sample_status[200][0][0] = "missing".to_owned();
    source.values_ri[201][0][0] = Some([0.0, 0.0]);
    source.values_ri[1000][0][0] = Some([0.0, 0.1]);
    let curve = source.magnitude_curve([0, 0]).unwrap();
    assert_eq!(curve.len(), 1001);
    assert_eq!(curve[0], (2e9, Some(0.0)));
    assert_eq!(curve[200], (source.frequency_hz[200], None));
    assert_eq!(curve[201], (source.frequency_hz[201], None));
    assert_eq!(curve[202], (source.frequency_hz[202], Some(0.0)));
    assert_eq!(curve[1000], (source.frequency_hz[1000], Some(-20.0)));
}

/// @brief 단일 표본의 양쪽 포트 범위를 검사하고 Z와 Y에서는 영 크기도 유효한 값으로 둔다.
#[test]
fn independent_curve_checks_both_ports_and_uses_linear_impedance_and_admittance()
{
    let mut source = single(&[[3.0, 4.0]]);
    for channel in [[0, 1], [1, 0], [usize::MAX, usize::MAX]]
    {
        assert!(matches!(source.magnitude_curve(channel), Err(Error::Schema(_))));
    }
    for (kind, unit) in [("Z", "ohm"), ("Y", "S")]
    {
        source.parameter_kind = kind.to_owned();
        source.unit = unit.to_owned();
        source.values_ri[0][0][0] = Some([3.0, 4.0]);
        assert_eq!(source.magnitude_curve([0, 0]).unwrap(), [(2e9, Some(5.0))]);
        source.values_ri[0][0][0] = Some([0.0, 0.0]);
        assert_eq!(source.magnitude_curve([0, 0]).unwrap(), [(2e9, Some(0.0))]);
    }
}

/// @brief 단위원 양쪽과 경계의 dB 값이 원본 및 비교 화면에서 한 비트도 달라지지 않는다.
#[test]
fn comparison_trace_matches_marker_rounding_near_unit_magnitude()
{
    let source = single(&[
        [1.0_f64.next_down(), 0.],
        [0.992546151641322, 0.12186934340514748],
        [1.0_f64.next_up(), 0.],
    ]);
    let planes = json!(["입력"]);
    let query = ComplexComparison { channel: [0, 0], right_port_order: vec![0], offset: 0, limit: 3 };
    let page = source.compare(&source, [&planes, &planes], &query).unwrap();
    let trace = source.comparison_trace(&source, &page, &query);
    let curve = source.magnitude_curve(query.channel).unwrap();
    assert_eq!(trace.len(), 3);
    for (index, sample) in trace.iter().enumerate()
    {
        let marker = source.marker([0, 0], sample.frequency_hz).unwrap();
        assert_eq!(curve[index], (sample.frequency_hz, sample.magnitude[0]));
        assert_eq!(sample.magnitude, [marker["point"]["magnitude_db"].as_f64(); 2]);
        assert_eq!(page["points"][index]["difference_ri"], json!([0., 0.]));
    }
    assert!(trace[0].magnitude[0].unwrap() < 0.);
    assert_eq!(trace[1].magnitude, [Some(0.), Some(0.)]);
    assert!(trace[2].magnitude[0].unwrap() > 0.);
}

/// @brief 한 비트 다른 주파수와 같은 주파수의 마스크·기준 임피던스 오류를 각각 보존한다.
#[test]
fn adjacent_frequency_is_missing_and_does_not_shift_later_matches()
{
    let left = single(&[[0.25, 0.]; 4]);
    let mut right = single(&[[0.5, -0.25]; 4]);
    right.frequency_hz[0] = left.frequency_hz[0].next_up();
    right.valid_mask[1][0][0] = false;
    right.sample_status[1][0][0] = "missing".to_owned();
    right.z0_ohm.as_mut().unwrap()[2][0] = Some([50., 0.]);
    let planes = json!(["입력"]);
    let query = ComplexComparison { channel: [0, 0], right_port_order: vec![0], offset: 0, limit: 4 };
    let page = left.compare(&right, [&planes, &planes], &query).unwrap();
    let points = &page["points"];
    assert_eq!(page["frequency_policy"], "exact_only");
    assert!(points[0]["right_index"].is_null());
    assert_eq!(points[1]["right_index"], 1);
    assert_eq!(points[2]["right_index"], 2);
    let trace = left.comparison_trace(&right, &page, &query);
    let independent = right.magnitude_curve(query.channel).unwrap();
    assert_eq!(independent[0].0, left.frequency_hz[0].next_up());
    assert!(independent[0].1.is_some());
    assert!(independent[1].1.is_none());
    assert!(independent[2].1.is_some());
    assert_eq!(trace.len(), 4);
    let reasons = ["frequency_missing", "masked_sample", "z0_unknown_or_mismatch"];
    for (index, code) in reasons.iter().enumerate()
    {
        assert_eq!(points[index]["reasons"], json!([code]));
        assert!(points[index]["difference_ri"].is_null());
        assert!(trace[index].magnitude[0].is_some());
        assert!(trace[index].magnitude[1].is_none());
    }
    assert_eq!(points[3]["right_index"], 3);
    assert_eq!(points[3]["difference_ri"], json!([0.25, -0.25]));
    assert!(trace[3].magnitude[1].is_some());
}

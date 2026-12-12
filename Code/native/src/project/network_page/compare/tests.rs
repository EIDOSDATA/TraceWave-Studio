//! @brief 공통 표본과 비교 불가 사유를 원본 마커 및 두 궤적에서 교차 확인한다.

use super::ComplexComparison;
use crate::project::network_page::markers::single;
use serde_json::json;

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
    assert_eq!(trace.len(), 3);
    for (index, sample) in trace.iter().enumerate()
    {
        let marker = source.marker([0, 0], sample.frequency_hz).unwrap();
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

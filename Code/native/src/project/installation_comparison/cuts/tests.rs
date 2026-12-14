//! @brief 설치 방사 패턴이 두 실행의 직접 기록만 짝짓는지 확인한다.

use super::*;
use serde_json::Value;

mod recorded;

/// @brief 원본의 행 순서가 다르면 각각의 위치를 사용하며 임의로 바꾼 연결은 거부한다.
#[test]
fn selects_exact_pair_and_rejects_stale_indices()
{
    let first = json!({"center_m":[0.,0.,0.], "radius_m":1., "theta_deg":[0.,30.], "phi_deg":[0.,90.],
        "rows":[{"frequency_hz":2.8e9},{"frequency_hz":2.5e9}]});
    let mut second = first.clone();
    second["rows"].as_array_mut().unwrap().reverse();
    let mut report = InstallationComparison {
        inputs: [Value::Null, Value::Null], observations: [first, second],
        common: vec![[1,0], [0,1]], same_coordinates: Some(true),
    };
    assert_eq!(selected_rows(&report, 0).unwrap(), [1,0]);
    assert_eq!(selected_rows(&report, 1).unwrap(), [0,1]);
    assert!(selected_rows(&report, 2).is_err());
    report.common[0] = [0,0];
    assert!(selected_rows(&report, 0).is_err());
    report.common[0] = [1,0];
    for (key, value) in [("/center_m/2",0.001), ("/radius_m",1.001), ("/theta_deg/1",30.01),
        ("/phi_deg/1",89.99), ("/rows/0/frequency_hz",2500000001.)]
    {
        let original = report.observations[1].clone();
        *report.observations[1].pointer_mut(key).unwrap() = json!(value);
        assert!(selected_rows(&report, 0).is_err());
        report.observations[1] = original;
    }
    report.same_coordinates = None;
    assert!(selected_rows(&report, 0).is_err());
}

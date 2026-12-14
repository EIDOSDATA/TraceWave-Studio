//! @brief 최대 차이의 출처와 직접 표본을 구별한다.

use super::{peak, sample};
use serde_json::json;

/// @brief 비교 행의 순번과 관계없이 실제 수준과 측정 위치가 온전해야 한다.
#[test]
fn only_recorded_adjacent_levels_are_accepted()
{
    let mut pair = json!({"left":1,"right":2,"port":{"metrics":{
        "worst_s11_frequency_hz":4.0e9,"max_s11_complex_delta":0.0}}});
    assert_eq!(peak(&pair, false, 3).unwrap(), ([1, 2], 4.0e9, 0.));
    assert!(peak(&pair, true, 3).is_err());
    assert!(peak(&pair, false, 2).is_err());
    pair["left"] = json!(0);
    assert!(peak(&pair, false, 3).is_err());
    pair["left"] = json!(null);
    assert!(peak(&pair, false, 3).is_err());
}

/// @brief 정확한 영은 유지하고 대체 표본이나 누락 값은 거부한다.
#[test]
fn peak_samples_must_match_the_exact_frequency()
{
    let marker = json!({"found":true,"point":{"frequency_hz":2.0,"valid":true,
        "origin":"computed","index":0,"real":0.0,"imag":0.0}});
    assert_eq!(sample(&marker, 2.).unwrap(), [0., 0.]);
    assert!(sample(&marker, 2.001).is_err());
    for (key, value) in [("valid", json!(false)), ("origin", json!("interpolated")),
        ("origin", json!("derived")), ("origin", json!(null)),
        ("imag", json!(null)), ("real", json!(null)), ("index", json!(-1))]
    {
        let mut changed = marker.clone();
        changed["point"][key] = value;
        assert!(sample(&changed, 2.).is_err());
    }
}

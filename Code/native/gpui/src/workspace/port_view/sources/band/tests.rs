//! @brief 표본 이동과 표시 단위가 저장 급전의 대역 경계를 바꾸지 않는지 확인한다.

use super::{Position, position};
use serde_json::json;

/// @brief 하한과 상한을 모두 포함하고 바깥의 가장 가까운 부동소수점 값과 구별한다.
#[test]
fn includes_both_endpoints_without_rounding_neighbors()
{
    let lower = 1.25e9_f64;
    let upper = 3.75e9_f64;
    let port = json!({"validity_hz":{"min":lower,"max":upper}});
    assert_eq!(position(&port, lower.next_down()), Position::Below);
    assert_eq!(position(&port, lower), Position::Inside);
    assert_eq!(position(&port, upper), Position::Inside);
    assert_eq!(position(&port, upper.next_up()), Position::Above);
}

/// @brief 수치가 빠졌거나 범위가 잘못된 경우 남은 한계 하나로 결과를 단정하지 않는다.
#[test]
fn rejects_incomplete_or_invalid_bounds_and_invalid_samples()
{
    for band in [json!(null), json!({"min":1e9,"max":null}), json!({"min":null,"max":4e9}),
        json!({"min":0,"max":1e9}), json!({"min":2e9,"max":2e9}), json!({"min":5e9,"max":1e9})]
    {
        let port = json!({"validity_hz":band});
        assert_eq!(position(&port, 0.5e9), Position::Unknown);
        assert_eq!(position(&port, 6e9), Position::Unknown);
    }
    let port = json!({"validity_hz":{"min":1e9,"max":4e9}});
    for hz in [f64::NAN, f64::INFINITY, -1.0]
    {
        assert_eq!(position(&port, hz), Position::Unknown);
    }
}

/// @brief 정규화 값이 같은 이웃 표본에서도 선택 위치에 따라 안내와 접근성 문구가 달라진다.
#[test]
fn preserves_display_units_and_distinguishes_saved_design_from_result()
{
    let mut port = json!({"validity_hz":{"min":1.25e9,"max":3.75e9},"fields":[
        {"key":"validity_hz.min.value","value":"1.25"},{"key":"validity_hz.min.unit","value":"GHz"},
        {"key":"validity_hz.max.value","value":"3750"},{"key":"validity_hz.max.unit","value":"MHz"}]});
    assert_eq!(position(&port, 3.74e9).description(&port), "현재 저장 급전 · 유효 대역 안 · 1.25 GHz ~ 3750 MHz");
    assert_eq!(position(&port, 3.76e9).description(&port), "현재 저장 급전 · 유효 대역 밖 · 상한 초과 · 1.25 GHz ~ 3750 MHz");
    assert!(position(&port, 1.24e9).description(&port).contains("하한 미만"));
    port["validity_hz"]["max"] = json!(null);
    port["fields"][2]["value"] = json!("");
    assert_eq!(position(&port, 3.76e9).description(&port), "현재 저장 급전 · 유효 대역 미정 · 하한 1.25 GHz · 상한 미정");
}

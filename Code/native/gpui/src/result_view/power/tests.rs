//! @brief 선택 원본의 관측 주파수와 구동 전력·효율의 출처, 정밀도 및 미기록 처리를 검증한다.

use super::{component_rows, efficiency_rows, observation, reference};
use serde_json::{Value, json};

/// @brief 표에 행을 추가하거나 검사 순서를 바꿔도 같은 접근성 식별자로 값을 확인한다.
fn cells<'a>(rows: &'a [(String, Vec<String>)], id: &str) -> &'a [String]
{
    &rows.iter().find(|(key, _)| key == id).expect("해당 전력 항목이 필요합니다.").1
}

/// @brief 주파수에 따라 부호가 있는 잔차와 미기록인 잔차를 구분하고 손실을 임의로 채우지 않는다.
#[test]
fn displays_recorded_signed_residual_and_missing_independent_losses()
{
    let metrics = json!({"table_rows":[
        {"frequency_hz":2500000000.,"key":"residual","label":"전력 수지 잔차","unit":"W*s^2",
            "state":"computed_unvalidated","value":-2e-30},
        {"frequency_hz":2800000000.,"key":"residual","label":"전력 수지 잔차","unit":"W*s^2",
            "state":"not_recorded","value":null},
        {"frequency_hz":2500000000.,"key":"total_efficiency","label":"총 효율","unit":"%",
            "state":"computed_unvalidated","value":1.,"denominator":"incident"}
    ]});
    let sample = json!({"independent_losses":[]});
    let rows = component_rows(&metrics, &sample, 2500000000.);
    assert_eq!(rows.len(), 3);
    assert_eq!(cells(&rows, "result-power-residual")[1], "-2.00000000e-30 W·s²");
    for id in ["result-power-conductor-loss", "result-power-dielectric-loss"]
    {
        assert_eq!(cells(&rows, id)[1], "—");
        assert_eq!(cells(&rows, id)[3], "미기록");
    }
    let later = component_rows(&metrics, &sample, 2800000000.);
    assert_eq!(cells(&later, "result-power-residual")[1], "—");
    assert_eq!(cells(&later, "result-power-residual")[3], "미기록");
}

/// @brief 포트 전용 결과와 해시 불일치 및 관측 범위 오류를 서로 다르게 처리한다.
#[test]
fn checks_observation_source_and_frequency()
{
    let detail = json!({"source":{"kind":"solver","artifact_id":"original"},
        "pin":{"identity_hash":"revision","dataset_sha256":"network"}});
    let mut metrics = detail.clone();
    metrics["status"] = json!("unavailable");
    assert!(observation(&detail, &metrics, 0).unwrap().is_none());
    metrics["status"] = json!("computed_unvalidated");
    metrics["rows"] = json!([{"frequency_hz":2.5e9},{"frequency_hz":2.8e9},{}]);
    assert_eq!(observation(&detail, &metrics, 1).unwrap().unwrap().1, 2.8e9);
    assert!(observation(&detail, &metrics, 2).is_err());
    assert!(observation(&detail, &metrics, 3).is_err());
    metrics["source"]["artifact_id"] = json!("other");
    assert!(observation(&detail, &metrics, 0).is_err());
    metrics["source"] = detail["source"].clone();
    metrics["pin"]["dataset_sha256"] = json!("changed");
    assert!(observation(&detail, &metrics, 0).is_err());
}

/// @brief 반사 전력의 부호와 계산 근거를 유지하고 방사 기록에 다른 표본을 섞지 않는다.
#[test]
fn separates_derived_reflection_from_radiation()
{
    let metrics = json!({"table_rows":[
        {"frequency_hz":2.5e9,"key":"reflected","unit":"W*s^2","value":-0.25,"state":"computed_unvalidated"},
        {"frequency_hz":2.5e9,"key":"radiated","unit":"W*s^2","value":1.68844173e-30,"state":"computed_unvalidated"},
        {"frequency_hz":2.8e9,"key":"radiated","unit":"W*s^2","value":5.34774399e-30,"state":"computed_unvalidated"}
    ]});
    let rows = component_rows(&metrics, &Value::Null, 2.5e9);
    assert_eq!(cells(&rows, "result-power-reflected")[1], "-2.50000000e-1 W·s²");
    assert_eq!(cells(&rows, "result-power-reflected")[2], "파생 · 입사 − 수용");
    assert_eq!(cells(&rows, "result-power-radiated")[1], "1.68844173e-30 W·s²");
    assert_eq!(cells(&rows, "result-power-radiated")[2], "NF2FF 기록");
}

/// @brief 100%를 넘는 비율을 자르지 않고 0과 작은 양수, 서로 다른 분모를 보존한다.
#[test]
fn keeps_extreme_percentages_and_denominators()
{
    let metrics = json!({"table_rows":[
        {"frequency_hz":2.5e9,"key":"radiation_efficiency","unit":"%","denominator":"accepted","value":120.},
        {"frequency_hz":2.5e9,"key":"total_efficiency","unit":"%","denominator":"incident","value":1e-17},
        {"frequency_hz":2.8e9,"key":"total_efficiency","unit":"%","denominator":"incident","value":0.}
    ]});
    let rows = efficiency_rows(&metrics, &Value::Null, 2.5e9);
    assert_eq!(cells(&rows, "result-power-radiation_efficiency")[1], "120.00000000 %");
    assert_eq!(cells(&rows, "result-power-radiation_efficiency")[2], "수용 전력");
    assert_eq!(cells(&rows, "result-power-total_efficiency")[1], "1.00000000e-17 %");
    assert_eq!(cells(&rows, "result-power-total_efficiency")[2], "입사 전력");
    let other = efficiency_rows(&metrics, &Value::Null, 2.8e9);
    assert_eq!(cells(&other, "result-power-total_efficiency")[1], "0.00000000 %");
}

/// @brief 백분율 변환만 넘친 표본과 원래 비율도 미정인 표본을 구별한다.
#[test]
fn shows_finite_ratio_only_for_percentage_overflow()
{
    let metrics = json!({"table_rows":[
        {"frequency_hz":2.5e9,"key":"total_efficiency","unit":"%","denominator":"incident","value":null,"state":"overflow"}
    ]});
    let rows = efficiency_rows(&metrics, &json!({"total_efficiency":1e307}), 2.5e9);
    assert_eq!(rows[0].1[1], "비율 1.00000000e307");
    assert_eq!(rows[0].1[3], "백분율 범위 초과");
    let missing = efficiency_rows(&metrics, &json!({"total_efficiency":null}), 2.5e9);
    assert_eq!(missing[0].1[1], "—");
    assert_eq!(missing[0].1[3], "표현 범위 초과");
}

/// @brief 주파수 의존 기준을 단일 상수로 확정하지 않는다.
#[test]
fn preserves_recorded_and_frequency_dependent_references()
{
    let mut source = json!({"port_names":["P1","P2"],"z0_ohm":[[50.,0.],[75.,0.]]});
    assert_eq!(reference(&source), "포트 P1 (Z0 50 Ω) · P2 (Z0 75 Ω)");
    source["z0_frequency_dependent"] = json!(true);
    assert_eq!(reference(&source), "포트별 Z0 · 주파수별 회로망 기록");
}

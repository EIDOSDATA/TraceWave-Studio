//! @brief 연구 진행률과 동일 사례의 전력 수지 선택 복원을 검증한다.

use super::{StudyPower, browse_progress, completed_cases, level_order};
use gpui::{ScrollHandle, point, px};
use serde_json::{Value, json};
use uuid::Uuid;

/// @brief 중간 수준의 봉인 여부와 무관하게 전력 수지와 원본 결과를 수준 순으로 탐색한다.
#[test]
fn level_actions_keep_distinct_tab_stops()
{
    assert_eq!(level_order(0), [74, 75]);
    assert_eq!(level_order(2), [78, 79]);
    let order: Vec<_> = (0..6).flat_map(level_order).collect();
    assert_eq!(order, (74..86).collect::<Vec<_>>());
}

/// @brief 출처를 읽는 키는 명령 실행과 선택 이동을 가로채지 않고 본문 세로 위치만 바꾼다.
#[test]
fn progress_browsing_keeps_commands_and_modified_keys()
{
    let scroll = ScrollHandle::new();
    let at = point(px(-12.), px(-75.));
    scroll.set_offset(at);
    for key in ["tab", "enter", "space", "left", "right", "escape"]
    {
        assert!(!browse_progress(&scroll, key, false));
    }
    for key in ["home", "end", "pageup", "pagedown"]
    {
        assert!(!browse_progress(&scroll, key, true));
        assert_eq!(scroll.offset(), at);
        assert!(browse_progress(&scroll, key, false));
        assert_eq!(scroll.offset().x, at.x);
        if key == "home"
        {
            assert_eq!(scroll.offset().y, px(0.));
        }
        scroll.set_offset(at);
    }
}

/// @brief 서로 다른 연구와 계산을 구분할 수 있는 봉인 결과의 초기 선택을 만든다.
fn selection() -> StudyPower
{
    StudyPower
    {
        study: Uuid::from_u128(1),
        candidate: 0,
        run: Uuid::from_u128(2),
        frequency: None,
        report: Value::Null,
    }
}

/// @brief 주파수 대신 순번을 복원하는 문제를 검출하도록 기록 배열을 주입한다.
fn metrics(run: Uuid, frequencies: &[f64]) -> Value
{
    let rows = frequencies.iter().map(|hz| json!({"frequency_hz":hz})).collect::<Vec<_>>();
    json!({"source":{"kind":"solver","artifact_id":run},"pin":{"identity_hash":"fixed"},"rows":rows})
}

/// @brief 준비 완료나 비어 있는 결과 번호를 봉인 사례로 집계하지 않는다.
#[test]
fn counts_only_sealed_cases()
{
    let cases = [json!({"prepare":"completed","result_id":null}), json!({"result_id":"invalid"}),
        json!({"result_id":Uuid::from_u128(9)})];
    assert_eq!(completed_cases(&[]), 0);
    assert_eq!(completed_cases(&cases), 1);
    assert_eq!(completed_cases(&cases[2..]), 1);
}

/// @brief 같은 수준이라도 다른 연구나 교체된 결과에는 이전 전력 표를 표시하지 않는다.
#[test]
fn matches_only_same_study_level_and_run()
{
    let power = selection();
    let mut progress = json!({"study_id":power.study,"cases":[{"result_id":power.run}]});
    assert!(power.matches(&progress));
    progress["study_id"] = json!(Uuid::from_u128(3));
    assert!(!power.matches(&progress));
    progress["study_id"] = json!(power.study);
    progress["cases"] = json!([{"result_id":Uuid::from_u128(4)},{"result_id":power.run}]);
    assert!(!power.matches(&progress));
    progress["cases"] = json!([]);
    assert!(!power.matches(&progress));
}

/// @brief 동일한 원본을 다시 조회하면 선택한 기록 주파수를 유지하며 다른 표본으로 대체하지 않는다.
#[test]
fn restores_exact_frequency_after_reordering()
{
    let mut power = selection();
    power.replace_report(metrics(power.run, &[2.5e9, 2.8e9])).unwrap();
    assert_eq!(power.frequency, Some(2.5e9));
    power.frequency = Some(2.8e9);
    power.replace_report(metrics(power.run, &[2.8e9, 2.5e9])).unwrap();
    assert_eq!(power.frequency, Some(2.8e9));
    assert!(power.replace_report(metrics(power.run, &[2.5e9])).is_err());
    let mut changed = metrics(power.run, &[2.8e9]);
    changed["pin"]["identity_hash"] = json!("changed");
    assert!(power.replace_report(changed).is_err());
    assert!(power.replace_report(metrics(Uuid::from_u128(7), &[2.8e9])).is_err());
}

/// @brief 전력 기록이 없는 결과에서 0 Hz 표본을 만들지 않는다.
#[test]
fn keeps_unrecorded_power_empty()
{
    let mut power = selection();
    power.replace_report(metrics(power.run, &[])).unwrap();
    assert!(power.frequency.is_none());
    assert!(power.rows(0.).is_empty());
}

/// @brief 다른 표본과 효율 행을 섞지 않고 선택 주파수의 부호와 미기록 상태를 보존한다.
#[test]
fn keeps_signed_and_missing_values_separate()
{
    let mut power = selection();
    let mut report = metrics(power.run, &[2.5e9, 2.8e9]);
    report["table_rows"] = json!([
        {"frequency_hz":2.5e9,"key":"incident","value":1.0},
        {"frequency_hz":2.8e9,"key":"reflected","value":-0.01},
        {"frequency_hz":2.8e9,"key":"residual","value":null},
        {"frequency_hz":2.8e9,"key":"radiation_efficiency","value":72.0}
    ]);
    power.replace_report(report).unwrap();
    let rows = power.rows(2.8e9);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["value"], -0.01);
    assert!(rows[1]["value"].is_null());
}

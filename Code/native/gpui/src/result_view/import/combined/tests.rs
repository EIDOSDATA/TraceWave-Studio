//! @brief 등록 검토의 전체 원문, 열 순서, 방향과 시료 분류를 회귀 검증한다.

use super::evidence::{classification, matches_source, pair, port_summary, range};
use serde_json::json;

/// @brief 주파수에 따라 달라지는 복소 기준과 명시하지 않은 급전은 선택 순서대로 구분한다.
#[test]
fn channel_ports_show_file_impedance_and_only_explicit_links()
{
    let detail = json!({"z0_ohm":[[75.0,0.0],null,[60.0,-2.0]],"z0_frequency_dependent":true});
    let summary = port_summary(&detail, [2, 0], |index| (index == 0).then(|| "P2".to_owned()));
    assert_eq!(summary, "파일 P1 · 첫 주파수 Z0 75 Ω → 급전 P2  /  파일 P3 · 첫 주파수 Z0 60 -2j Ω → 급전 미지정");
    assert_eq!(port_summary(&detail, [1, 1], |_| None), "파일 P2 · 첫 주파수 Z0 미정 → 급전 미지정");
}

/// @brief 배열 순서가 뒤집힌 다중 포트에서도 사용자가 고친 전송 방향별 열 번호를 읽는다.
#[test]
fn combined_review_reads_the_selected_direction_and_current_columns()
{
    let mut mapping = json!({"complex_format":"RI","pairs":[
        {"row":0,"column":2,"first_column":1,"second_column":7},
        {"row":2,"column":0,"first_column":4,"second_column":2}
    ]});
    assert_eq!(pair(&mapping, [2, 0]), "실수 열 4 · 허수 열 2");
    assert_eq!(pair(&mapping, [0, 2]), "실수 열 1 · 허수 열 7");
    assert_eq!(pair(&mapping, [0, 0]), "대응 미정");
    mapping["complex_format"] = json!("DB");
    assert_eq!(pair(&mapping, [2, 0]), "dB 열 4 · 위상 열 2");
    mapping["pairs"][1]["second_column"] = json!(null);
    assert_eq!(pair(&mapping, [2, 0]), "대응 미정");
}

/// @brief 등록할 전체 표본 수와 입력 분류에 실제 검증 여부를 섞지 않는다.
#[test]
fn combined_review_keeps_the_full_range_and_unverified_classification()
{
    let descriptor = json!({"sample_count":202,"frequency_min_hz":1000000000,"frequency_max_hz":1201000000});
    assert_eq!(range(&descriptor), "1000000000–1201000000 Hz · 202개");
    assert_eq!(range(&json!({})), "주파수 미정 · 표본 수 미정");
    assert_eq!(classification(&json!({"data_class":"synthetic_fixture"})), "합성 검증 자료");
    assert_eq!(classification(&json!({"data_class":"measurement"})), "사용자 제출 측정");
    assert_eq!(classification(&json!({})), "분류 미정");
}

/// @brief 시료와 교정 조건이 같아도 다른 급전, 다른 원문, 다른 자료 참조를 허용하지 않는다.
#[test]
fn combined_review_rejects_a_mismatched_anchor_and_changed_port_axes()
{
    let descriptor = json!({"port_ids":["a","b","c"],"reference_planes":[null,"직접 선언",null]});
    let review = json!({"descriptor":descriptor,"record_id":"자료"});
    let candidate = json!({"descriptor":descriptor,"dataset_id":"자료","record":{"data_anchor":{
        "dataset_id":"자료","raw":{"sha256":"원문"}
    }}});
    assert!(matches_source(&review, "원문", &candidate));
    assert!(!matches_source(&review, "다른 원문", &candidate));
    for (path, value) in [
        ("/descriptor/port_ids/1", "다른 급전"),
        ("/descriptor/reference_planes/1", "다른 기준면"),
        ("/record/data_anchor/dataset_id", "이전 자료"),
        ("/dataset_id", "이전 자료"),
    ]
    {
        let mut changed = candidate.clone();
        *changed.pointer_mut(path).unwrap() = json!(value);
        assert!(!matches_source(&review, "원문", &changed));
    }
}

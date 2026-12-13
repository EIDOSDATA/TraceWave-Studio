//! @brief 개정과 대상 일치, 채택·사용자 변경의 차이, 미정과 0, 이전 S11의 원본 고정을 확인한다.

use super::{Uuid, Value, compare, json, records, results, samples, sources, values};

/// @brief 다른 목표의 사유나 개정이 섞이면 행 전체를 거부한다.
#[test]
fn rejects_a_different_target_or_history_revision()
{
    let target = Uuid::from_u128(7);
    let saved = Uuid::from_u128(8);
    let head = Uuid::from_u128(9);
    let mut report = json!(
    {
        "saved_revision":saved, "history_revision":head, "records":[{"label":"목표"}],
        "history":[[saved,head,"target.set","이름"]], "history_total":1, "history_context":[{"target_id":target}]
    });
    assert!(records::matches_target(&report, target, saved, head));
    assert!(!records::matches_target(&report, target, saved, saved));
    assert!(!records::matches_target(&report, saved, saved, head));
    report["history_context"] = json!([]);
    assert!(!records::matches_target(&report, target, saved, head));
}

/// @brief 최초 채택 이전에는 목표가 없으며 이름 변경으로 대역이나 출처의 기본 상태가 바뀌지 않는다.
#[test]
fn a_rename_does_not_change_the_reference_band()
{
    let id = Uuid::from_u128(3);
    let initial = json!(
    {
        "id":id, "name":"LoRaWAN", "source_refs":["원문"],
        "band":{"start":{"value_si":863000000, "display_unit":"MHz", "status":"source_default"}}
    });
    let mut renamed = initial.clone();
    renamed["name"] = json!("수정한 목표");
    renamed["source_refs"] = json!(["원문","사용자 변경 사유"]);
    let adoption = compare::differences(None, Some(&initial));
    assert_eq!(adoption[0].before, "목표 없음");
    let changes = compare::differences(Some(&initial), Some(&renamed));
    assert_eq!(changes[0].after, "수정한 목표");
    assert!(changes[0].changed);
    let band = changes.iter().find(|row| row.id == "start").unwrap();
    assert_eq!(band.before, "863 MHz · 출처 기본값");
    assert_eq!(band.before, band.after);
    assert!(!band.changed);
    assert_eq!(changes.iter().find(|row| row.id == "origin").unwrap().after, "원문\n사용자 변경 사유");
    let document = json!({"targets":[initial]});
    assert!(compare::target(&document, Uuid::from_u128(2)).is_none());
    assert_eq!(compare::target(&document, id).unwrap()["name"], "LoRaWAN");
}

/// @brief 기본 대역의 정수부는 전후 비교와 일치하고 사용자 입력의 끝자리와 소수 표본은 보존된다.
#[test]
fn source_band_labels_preserve_user_precision()
{
    for (input, status, expected) in [
        ("863.0", "source_default", "863 MHz"),
        ("868.1", "source_default", "868.1 MHz"),
        ("870.0", "user_entered", "870.0 MHz"),
        ("870.000", "user_entered", "870.000 MHz"),
    ]
    {
        let fields = json!([
            {"key":"band.start.value","value":input},
            {"key":"band.start.unit","value":"MHz"},
            {"key":"band.start.status","value":status}
        ]);
        assert_eq!(values::quantity(&fields, "band.start").0, expected);
        assert_eq!(fields[0]["value"], input);
    }
}

/// @brief 사용자가 적은 수치 0을 미정으로 표시하지 않으며 명시적인 원문 주소만 연결한다.
#[test]
fn keeps_zero_and_limits_source_links()
{
    let fields = json!([
        {"key":"reference_impedance.value","value":"0"},
        {"key":"reference_impedance.unit","value":"ohm"},
        {"key":"reference_impedance.status","value":"user_entered"},
        {"key":"source_refs","value":["https://example.org/spec", "https://example.org/spec",
            "https://x@example.org/spec", "file:///tmp/spec", "http://example.org/spec", "https://example.org/x y"]}
    ]);
    assert_eq!(values::quantity(&fields, "reference_impedance"), ("0 ohm".to_owned(), "사용자 입력".to_owned()));
    assert_eq!(values::quantity(&fields, "band.reference").0, "미정");
    assert_eq!(sources::links(&fields), [("https://example.org/spec", "example.org")]);
}

/// @brief 원래 S11의 마지막 쪽이 짧더라도 위조된 자료 해시, 다른 채널과 표본 누락은 거부한다.
#[test]
fn historical_samples_require_the_pinned_s11_and_exact_offset()
{
    let detail = json!({"source":{"kind":"solver","artifact_id":"first"},
        "pin":{"identity_hash":"identity","dataset_sha256":"hash"}});
    let mut response = detail.clone();
    response["page"] = json!({"parameter_kind":"S","channel":{"row":0,"column":0},"total":6,"offset":5,
        "samples":[{"index":5,"frequency_hz":2e9}]});
    assert!(results::valid_page(&detail, &response, 5));
    assert!(!results::valid_page(&detail, &response, 0));
    for key in ["/source","/pin/dataset_sha256","/page/parameter_kind","/page/channel/row","/page/samples/0/frequency_hz"]
    {
        let mut altered = response.clone();
        *altered.pointer_mut(key).unwrap() = Value::Null;
        assert!(!results::valid_page(&detail, &altered, 5));
    }
    assert_eq!(results::step(0, 0, true), None);
    assert_eq!(results::step(0, 2, false), None);
    assert_eq!(results::step(0, 2, true), Some(1));
    assert_eq!(results::step(1, 2, true), None);
}

/// @brief S11 영점의 무한대와 유효한 0 dB를 미기록 자료와 구분한다.
#[test]
fn a_zero_decibel_sample_is_not_missing()
{
    assert!(samples::sample(&json!({"magnitude_db":0})).contains("0.00000000 dB"));
    assert!(samples::sample(&json!({"magnitude_db_state":"negative_infinity"})).contains("−∞ dB"));
    assert!(samples::sample(&json!({})).contains("크기 미정"));
}

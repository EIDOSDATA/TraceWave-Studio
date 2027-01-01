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

/// @brief 표본 비교에 쓰는 원래 입력 단위와 출처 상태를 고정한다.
fn explicit(points: &[u64]) -> Value
{
    let frequencies = points.iter().map(|mhz|
    {
        json!({"value_si": mhz * 1_000_000, "display_unit":"MHz", "status":"source_default", "source_refs":["기존"]})
    }).collect::<Vec<_>>();
    json!({"name":"시험", "band":{"sampling":{"kind":"explicit","frequencies":frequencies}}})
}

/// @brief 앞 다섯 표본이 같아도 여섯째 주파수와 상태를 원래 단위로 보여 준다.
#[test]
fn a_late_sample_change_keeps_its_index_and_status()
{
    let before = explicit(&[2402, 2405, 2406, 2408, 2410, 2412, 2414]);
    let mut after = before.clone();
    let sixth = &mut after["band"]["sampling"]["frequencies"][5];
    sixth["value_si"] = json!(2413000000_u64);
    sixth["status"] = json!("user_entered");
    let changes = compare::differences(Some(&before), Some(&after));
    let rows = records::comparison_rows(&changes, 0);
    assert_eq!(rows[0].0, "target-history-diff-sampling");
    assert_eq!(rows[0].1[0], "주파수 변경");
    assert_eq!(rows[0].1[1], "6번 · 2412 MHz · 출처 기본값");
    assert_eq!(rows[0].1[2], "6번 · 2413 MHz · 사용자 입력");
    assert_eq!(changes.iter().filter(|change| change.changed).count(), 1);
}

/// @brief 중간 삽입과 삭제에서 뒤로 밀린 원래 주파수는 변경으로 세지 않는다.
#[test]
fn inserts_and_deletes_do_not_shift_unmodified_samples()
{
    let original = explicit(&[1, 3, 5, 7, 8, 9]);
    let edited = explicit(&[1, 2, 3, 5, 7, 9]);
    let changes = compare::differences(Some(&original), Some(&edited));
    let rows: Vec<_> = changes.iter().filter(|row| row.sample).collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "표본 추가");
    assert_eq!(rows[0].before, "해당 없음");
    assert_eq!(rows[0].after, "2번 · 2 MHz · 출처 기본값");
    assert_eq!(rows[1].title, "표본 삭제");
    assert_eq!(rows[1].before, "5번 · 8 MHz · 출처 기본값");
    assert_eq!(rows[1].after, "해당 없음");
}

/// @brief SI 값이 같아도 표시 단위 또는 출처가 달라지면 그 차이를 명시한다.
#[test]
fn sample_unit_and_reference_changes_are_visible()
{
    let original = explicit(&[2402, 2404]);
    let mut edited = original.clone();
    let samples = &mut edited["band"]["sampling"]["frequencies"];
    samples[0]["display_unit"] = json!("GHz");
    samples[1]["source_refs"] = json!(["기존","추가"]);
    let changes = compare::differences(Some(&original), Some(&edited));
    let rows = records::comparison_rows(&changes, 0);
    assert_eq!(rows[0].1[0], "표시 단위만 변경");
    assert_eq!(rows[1].1[0], "표본");
    assert!(rows[0].1[1].contains("2402 MHz"));
    assert!(rows[0].1[2].contains("2.402 GHz"));
    assert!(rows[1].1[1].ends_with("출처 2번 · 없음"));
    assert!(rows[1].1[2].ends_with("출처 2번 · 추가"));
}

/// @brief 표본 두 번째 쪽도 원래 순번과 상태를 보존하며 같은 SI 값의 단위 편집을 구별한다.
#[test]
fn unit_only_change_requires_the_same_sample_value_status_and_source_on_each_page()
{
    let original = explicit(&[2402, 2404, 2406, 2408, 2410, 2412]);
    let mut edited = original.clone();
    for sample in edited["band"]["sampling"]["frequencies"].as_array_mut().unwrap()
    {
        sample["display_unit"] = json!("kHz");
    }
    let last = |edited: &Value|
    {
        let changes = compare::differences(Some(&original), Some(edited));
        records::comparison_rows(&changes, 1).remove(0)
    };
    let (id, row) = last(&edited);
    assert_eq!(id, "target-history-diff-sampling");
    assert_eq!(row, ["표시 단위만 변경", "6번 · 2412 MHz · 출처 기본값", "6번 · 2412000 kHz · 출처 기본값", "변경"]);
    edited["band"]["sampling"]["frequencies"][5]["status"] = json!("user_entered");
    assert_eq!(last(&edited).1[0], "표본");
    edited["band"]["sampling"]["frequencies"][5]["status"] = json!("source_default");
    edited["band"]["sampling"]["frequencies"][5]["source_refs"] = json!(["다른 근거"]);
    assert_eq!(last(&edited).1[0], "표본");
    edited["band"]["sampling"]["frequencies"][5]["value_si"] = json!(2413000000_u64);
    assert_eq!(last(&edited).1[0], "주파수 변경");
}

/// @brief 최대 표본의 마지막 쪽까지 원래 순번을 유지하고 각 쪽에 일반 입력도 함께 둔다.
#[test]
fn sample_pages_reach_the_last_edit_without_repeating_the_first()
{
    let before = explicit(&(1..=1001).collect::<Vec<_>>());
    let after = explicit(&(1002..=2002).collect::<Vec<_>>());
    let changes = compare::differences(Some(&before), Some(&after));
    let first = records::comparison_rows(&changes, 0);
    assert_eq!(first.iter().filter(|(id, _)| id.starts_with("target-history-diff-sampling")).count(), 5);
    assert_eq!(first[4].1[2], "5번 · 1006 MHz · 출처 기본값");
    let last = records::comparison_rows(&changes, 200);
    assert_eq!(last[0].1[1], "1001번 · 1001 MHz · 출처 기본값");
    assert_eq!(last[0].1[2], "1001번 · 2002 MHz · 출처 기본값");
    assert_eq!(last[1].0, "target-history-diff-name");
}

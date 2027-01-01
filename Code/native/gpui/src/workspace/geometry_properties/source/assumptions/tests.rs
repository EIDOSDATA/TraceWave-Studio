//! @brief 보존 원문의 조건, 누락, 사용자값과 목표 개정 대응을 확인한다.

use super::{conditions, snapshot, summary, table, target};
use serde_json::{Value, json};

/// @brief 제품에 포함된 원문 카드의 조건·표현·순서를 그대로 시험에 사용한다.
fn cards() -> Value
{
    serde_json::from_str(include_str!("../../../../../../src/project/template/cards.json")).unwrap()
}

/// @brief 작은 창에서 G009의 두께와 환산값, 확인 상태 및 미정 항목의 끝 단어를 분리하지 않는다.
#[test]
fn wrapped_conditions_keep_dimensions_and_korean_words_together()
{
    let source = cards();
    let conditions = conditions::condition_rows(&source[5]);
    let conflict = &conditions[0].fields;
    let groups = table::word_groups(&conflict[1]);
    assert!(groups.contains(&"0.8 mm와"));
    assert!(groups.contains(&"0.034 inch(0.8636 mm)를"));
    assert_eq!(table::word_groups(&conflict[2]).last(), Some(&"보류"));
    let unknown = source[3]["evidence"]["unknown"][0].as_str().unwrap();
    assert_eq!(table::word_groups(unknown).last(), Some(&"조건"));
    for card in &source.as_array().unwrap()[2..=5]
    {
        for row in conditions::condition_rows(card)
        {
            for value in row.fields
            {
                assert_eq!(table::word_groups(&value).join(" "), value);
            }
        }
    }
}

/// @brief 같은 문헌을 쓰는 카드도 개별 원문에 적힌 불일치와 생략 수만 읽는다.
#[test]
fn folded_summary_matches_the_adopted_card()
{
    let source = cards();
    for (index, expected) in [
        (2, "원문 불일치 기록 미제공 · 생략 4건 · 미정 2건"),
        (3, "원문 불일치 0건 · 생략 2건 · 미정 2건"),
        (4, "원문 불일치 0건 · 생략 3건 · 미정 2건"),
        (5, "원문 불일치 1건 · 생략 3건 · 미정 2건"),
    ]
    {
        let evidence = &source[index]["evidence"];
        assert_eq!(summary::review_counts(evidence), expected);
        let rows = conditions::omission_rows(evidence);
        for (row, value) in rows.iter().zip(evidence["omitted"].as_array().unwrap())
        {
            assert_eq!(row.fields[0], value.as_str().unwrap());
            assert!(row.fields[1].starts_with("생략 · "));
        }
        assert_eq!(rows.iter().filter(|row| row.fields[1].starts_with("미정 · ")).count(), 2);
    }
}

/// @brief 미제공 및 읽을 수 없는 옛 자료를 확인할 것이 없는 목록으로 표시하지 않는다.
#[test]
fn unavailable_lists_are_distinct_from_empty_lists()
{
    let evidence = json!({"omitted": [], "unknown": "미상"});
    assert_eq!(summary::review_counts(&evidence), "원문 불일치 기록 미제공 · 생략 0건 · 미정 기록 미제공");
    assert_eq!(conditions::omission_rows(&evidence)[1].fields[0], "미정 · 기록 미제공");
}

/// @brief 공통 PDF가 같은 경우에도 실제 두께 상충은 G009의 기록으로만 남아야 한다.
#[test]
fn shared_pdf_does_not_copy_the_conflicting_thickness_between_cards()
{
    let source = cards();
    assert_eq!(source[4]["evidence"]["sha256"], source[5]["evidence"]["sha256"]);
    for (index, count) in [(4, 0), (5, 1)]
    {
        let rows = conditions::condition_rows(&source[index]);
        let conflicts = rows.iter().filter(|row| row.id.starts_with("geometry-source-conflict-")).collect::<Vec<_>>();
        assert_eq!(conflicts.len(), count);
        if index == 5
        {
            assert!(conflicts[0].warning);
            assert!(conflicts[0].fields[1].contains("0.8 mm와 0.034 inch(0.8636 mm)"));
        }
        assert!(!rows.iter().any(|row| row.id.contains("estimate") || row.id.contains("user-assumption")));
    }
}

/// @brief G031은 원문 좌표 해석과 부품 생략을 분리하고 미정 조건까지 누락 없이 표시한다.
#[test]
fn partial_arc_preserves_coordinate_precision_and_all_recorded_omissions()
{
    let source = cards();
    let arc = &source[2];
    let evidence = &arc["evidence"];
    let rows = conditions::condition_rows(arc);
    assert!(rows.iter().any(|row| row.fields[1].contains("0.00254 mm")));
    assert!(rows.iter().any(|row| row.fields[1].contains("CCW sweep")));
    assert!(rows.iter().any(|row| row.fields[1].contains("2.2 nH")));
    let omitted = conditions::omission_rows(evidence);
    assert_eq!(omitted.len(), 6);
    assert!(omitted[2].fields[0].contains("L1/C4/BAL-NRF02D3"));
    assert!(omitted[4].fields[1].contains("미정"));
    let missing = conditions::omission_rows(&json!({"omitted": []}));
    assert!(missing[0].fields[0].contains("기재 항목 없음"));
    assert!(missing[1].fields[0].contains("기록 미제공"));
}

/// @brief 사용자 가정의 공백과 확인 여부를 임의 정규화하지 않고 원래 식을 유지한다.
#[test]
fn user_assumption_is_not_a_verification_or_current_target()
{
    let mut record = cards()[3].clone();
    record["estimate"] = json!({
        "recipe": record["seed_recipes"][3], "conditions_verified": false,
        "user_assumption": "  사용자 가정  ", "frequency": "2.45 GHz", "length": "29.8262904643 mm"
    });
    let rows = conditions::condition_rows(&record);
    assert!(rows.iter().any(|row| row.fields[1] == "사용자 가정 ·   사용자 가정  "));
    assert!(rows.iter().any(|row| row.fields[1] == "채택 당시 조건 확인 · 미검증"));
    assert!(rows.iter().any(|row| row.fields[1].contains("0.75*c0")));
    assert_eq!(conditions::generated(&json!({"generated_port_count": 0})), "생성 도체 미정 · 생성 포트 0개");
}

/// @brief 원문·직접 입력·현재값을 나누고 다른 개정·해시·도체의 보조 정보는 연결하지 않는다.
#[test]
fn edited_arm_is_bound_to_one_origin_and_the_requested_geometry()
{
    let report = json!({"revision_id":"head","geometry_id":"arm","adoption":{
        "instance_id":"first","base_revision":"before","record_hash":"r","source_hash":"s",
        "evidence":{"geometry_id":"G008"},
        "values":[{"label":"길이","original":"19.8628 mm","adopted":"20.25 mm","current":"21 mm",
            "status":"채택 이후 변경"}]
    }});
    let mut doc = json!({"revision_id":"head","extensions":{"rfad.template-origin":{"instances":[{
        "id":"first","base_revision":"before","record_hash":"r","source_document_hash":"s",
        "card":{"input_fields":[{"key":"arm_length","label":"길이"}],"evidence":{"geometry_id":"G008"}},
        "requested_inputs":{"arm_length":{"value":"20.250","unit":"mm"}},"objects":{"geometry":[{"id":"arm"}]}
    }]}}});
    let snapshot = snapshot::collect(&doc, &report).unwrap();
    let fields = &snapshot.inputs[0].fields;
    assert_eq!(fields[1], "원문 19.8628 mm · 채택 20.25 mm · 현재 21 mm");
    assert_eq!(fields[2], "직접 입력 20.250 mm · 채택 이후 변경");
    for pointer in ["/revision_id", "/extensions/rfad.template-origin/instances/0/record_hash",
        "/extensions/rfad.template-origin/instances/0/source_document_hash",
        "/extensions/rfad.template-origin/instances/0/objects/geometry/0/id"]
    {
        let original = doc.pointer(pointer).unwrap().clone();
        *doc.pointer_mut(pointer).unwrap() = json!("other");
        assert!(snapshot::collect(&doc, &report).is_err());
        *doc.pointer_mut(pointer).unwrap() = original;
    }
}

/// @brief 같은 이름의 별도 목표와 해당 목표의 이름 변경 또는 삭제를 구별한다.
#[test]
fn target_comparison_requires_the_actual_selected_id()
{
    let target = json!({"id":"selected","revision_id":"r1","name":"채택 이름"});
    let item = json!({"target_snapshots":[target]});
    let mut document = json!({"targets":[{"id":"other","revision_id":"r1","name":"채택 이름"}]});
    assert!(target::links(&item, &document)[0].detail.contains("해당 목표 없음"));
    document["targets"][0] = target;
    assert!(target::links(&item, &document)[0].detail.contains("목표 유지"));
    document["targets"][0]["name"] = json!("바뀐 이름");
    document["targets"][0]["revision_id"] = json!("r2");
    let changed = &target::links(&item, &document)[0].detail;
    for part in ["채택 이름", "바뀐 이름", "r1", "r2"]
    {
        assert!(changed.contains(part));
    }
    assert!(target::links(&json!({"target_snapshots":[]}), &document)[0].detail.contains("채택 목표 없음"));
    assert!(target::links(&json!({}), &document)[0].detail.contains("기록 미제공"));
}

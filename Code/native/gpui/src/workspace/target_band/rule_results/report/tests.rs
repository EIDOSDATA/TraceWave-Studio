//! @brief 검사 당시의 이름·수치와 원문을 현재 선택과 독립적으로 대조한다.

use super::{Entry, RuleInputs, Uuid, copy_text, original};
use serde_json::{Value, json};

/// @brief 보고서 해시 또는 개정이 다르면 같은 행 ID로도 과거 동작을 적용할 수 없다.
#[test]
fn archived_check_keeps_exact_evidence_and_blocks_current_actions()
{
    let saved = Uuid::new_v4();
    let next = Uuid::new_v4();
    let conductor = Uuid::new_v4();
    let target = Uuid::new_v4();
    let row = json!({
        "id":"width", "rule":"minimum_width", "status":"failed", "message":"위반",
        "measured":0.12345678912345, "limit":0.18, "unit":"mm",
        "object_ids":[conductor], "location_mm":[9.5, 6.0625],
        "field_paths":["manufacturing_profiles.A.rules.minimum_width"], "source_refs":["제조 규격 1"]
    });
    let report = json!({
        "revision_id":saved, "revision_hash":"original", "scope":{"target_ids":[target]},
        "object_labels":{(conductor.to_string()):"당시 도체"}, "issues":[row], "checks":[row]
    });
    let inputs = RuleInputs::new();
    let request = Uuid::new_v4();
    let entry = Entry { id:"first", request, report:&report, inputs:&inputs, scope:0 };
    let key = entry.key(&row);
    let other = Entry { id:"second", request, report:&report, inputs:&inputs, scope:0 };
    assert!(entry.matches(&row, &key));
    assert!(!other.matches(&row, &key));
    let returned = Entry { request: Uuid::new_v4(), ..entry };
    assert!(!returned.matches(&row, &key));
    assert!(returned.matches(&row, &returned.key(&row)));
    assert_eq!(entry.current(saved, saved), Some(saved));
    assert!(entry.current(next, next).is_none());
    assert!(entry.current(saved, next).is_none());
    let page = entry.page(false, 0, None).unwrap();
    assert_eq!(page.count, 1);
    let summary = copy_text(page.selected, &entry);
    for expected in ["당시 도체", "0.12345678912345 mm", "제조 규격 1", "검사 위치 · X 9.5 mm · Y 6.0625 mm"]
    {
        assert!(summary.contains(expected));
    }
    assert!(summary.contains(&target.to_string()));
    let raw = original(page.selected).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&raw).unwrap(), row);
    assert_eq!(raw.as_bytes(), tracewave_core::canonical_bytes(&row).unwrap());
}

/// @brief 표시 행 수가 줄면 유효한 페이지와 선택으로 돌아가고 미평가 행을 빠뜨리지 않는다.
#[test]
fn integrated_report_preserves_issues_when_switching_pages_and_filters()
{
    let rows = (0..9).map(|i| json!({"id":format!("row-{i}"),"status":"passed"})).collect::<Vec<_>>();
    let report = json!({
        "checks":rows, "issues":[{"id":"missing","status":"not_evaluated"},{"id":"failed","status":"failed"}]
    });
    let inputs = RuleInputs::new();
    let entry = Entry { id:"original", request:Uuid::new_v4(), report:&report, inputs:&inputs, scope:0 };
    let last = entry.page(true, 8, Some("row-8")).unwrap();
    assert_eq!(last.count, 11);
    assert_eq!(last.selected["id"], "row-8");
    let problems = entry.page(false, 8, Some("row-8")).unwrap();
    assert_eq!((problems.start, problems.count), (0, 2));
    assert_eq!(problems.selected["id"], "failed");
    assert!(!entry.matches(problems.selected, &entry.key(last.selected)));
}

/// @brief 간격을 바로잡아도 첫 위반인 단락은 남고, 이전 간격의 열기·복사 요청은 만료한다.
#[test]
fn corrected_clearance_keeps_short_first_and_expires_previous_selection()
{
    let original = json!({"id":"gap","status":"failed","rule":"minimum_clearance","location_mm":[9.5,6.0625]});
    let corrected = json!({"id":"gap","status":"passed","rule":"minimum_clearance","location_mm":[9.5,6.0625]});
    let short = json!({"id":"short","status":"failed","rule":"different_net_short","location_mm":[9.5,6.0625]});
    let missing = json!({"id":"missing","status":"not_evaluated"});
    let before = json!({"checks":[original,missing,short],"issues":[missing,original,short]});
    let report = json!({"checks":[corrected,missing,short],"issues":[missing,short]});
    let inputs = RuleInputs::new();
    let old = Entry { id:"before", request:Uuid::new_v4(), report:&before, inputs:&inputs, scope:0 };
    assert_eq!(old.page(false, 0, None).unwrap().selected, &original);
    let stale = old.key(&original);
    let current = Entry { id:"after", request:Uuid::new_v4(), report:&report, ..old };
    let problems = current.page(false, 0, Some("gap")).unwrap();
    assert_eq!(problems.count, 2);
    assert_eq!(problems.selected, &short);
    let all = current.page(true, 0, Some("gap")).unwrap();
    assert_eq!(all.selected, &corrected);
    assert!(!current.matches(all.selected, &stale));
    assert!(current.matches(all.selected, &current.key(all.selected)));
}

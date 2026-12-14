//! @brief 전계 연구 선택 변경, 오래된 격자 계획과 손상 자료가 표에 남지 않도록 검사한다.

use super::{Grid, Value, digits, summary, table::resources};
use serde_json::json;
use uuid::Uuid;

/// @brief 기준과 두 국부 격자의 대표 간격이 같아도 점 수와 메모리 열은 달라야 한다.
#[test]
fn resource_cells_keep_points_and_round_estimates_up()
{
    let cases = [
        (121104, 153594368, "121,104", "147 MiB"),
        (128673, 154805408, "128,673", "148 MiB"),
        (133719, 155612768, "133,719", "149 MiB"),
    ];
    let mut evidence = Vec::new();
    for (points, bytes, count, estimate) in cases
    {
        let row = json!({"grid_points":points, "estimated_memory_bytes":bytes});
        assert_eq!(resources(Some(&row)), [count, estimate]);
        evidence.push(row);
    }
    assert!(summary(&evidence).unwrap().contains("12,615개 증가"));
    assert!(summary(&evidence).unwrap().contains("155,612,768바이트"));
    assert!(summary(&evidence[..1]).unwrap().contains("기준 격자"));
    assert_eq!(digits(1000), "1,000");
    assert_eq!(digits(0), "0");
    assert_eq!(resources(None), ["확인 불가", "확인 불가"]);
    assert_eq!(resources(Some(&json!({"grid_points":1,"estimated_memory_bytes":0}))), resources(None));
}

/// @brief 대상, 순서, 후보 수나 계획 하나라도 다르면 전체 격자 수치를 보류한다.
#[test]
fn estimates_belong_to_the_selected_ordered_plan_set()
{
    let id = Uuid::new_v4();
    let cases = json!([
        {"plan_sha256":"a".repeat(64),"grid_points":121104,"estimated_memory_bytes":153594368},
        {"plan_sha256":"b".repeat(64),"grid_points":128673,"estimated_memory_bytes":154805408}
    ]);
    let report = json!({"study_id":id,"field_adaptive":{},"cases":cases});
    let mut grid = Grid::default();
    assert!(!grid.accepts(&report));
    grid.checked = Some(Ok(json!({"study_id":id,"cases":cases})));
    assert!(grid.accepts(&report));
    let mut changed = report.clone();
    changed["study_id"] = json!(Uuid::new_v4());
    assert!(!grid.accepts(&changed));
    changed = report.clone();
    changed["cases"].as_array_mut().unwrap().swap(0, 1);
    assert!(!grid.accepts(&changed));
    changed["cases"] = json!([cases[0]]);
    assert!(!grid.accepts(&changed));
    changed = report.clone();
    changed["cases"][1]["plan_sha256"] = Value::Null;
    assert!(!grid.accepts(&changed));
    grid.checked = Some(Err("계획 파일 손상".to_owned()));
    assert!(!grid.accepts(&report));
    assert!(grid.accepts(&json!({"study_id":id,"cases":cases})));
}

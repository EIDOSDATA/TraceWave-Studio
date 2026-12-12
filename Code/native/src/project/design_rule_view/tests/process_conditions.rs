//! @brief 보존 자료 FB041의 마스크 조건별 한계를 대조하고 실제 발주 승인과 구분한다.

use crate::Project;
use serde_json::{Value, json};
use uuid::Uuid;

/// @brief 보존 원문에 명시된 코일 폭·간격만 직접 입력하고 나머지 공정값을 채우지 않는다.
fn coil_limits(mm: &str) -> Value
{
    json!({
        "name": "코일 한계 비교",
        "version": "FB041 2026-11-11",
        "minimum_width.mode": "value",
        "minimum_width.value": mm,
        "minimum_clearance.mode": "value",
        "minimum_clearance.value": mm,
    })
}

/// @brief 공정 조건별 도체 폭 판정과 미확정 항목을 구별한다.
fn verify_width(report: &Value, status: &str, limit: f64, sources: &Value)
{
    let checks = report["checks"].as_array().unwrap();
    let width = checks.iter().find(|row| row["rule"] == "minimum_width").unwrap();
    assert_eq!(width["status"], status);
    assert_eq!(width["unit"], "mm");
    assert!((width["measured"].as_f64().unwrap() - 0.2).abs() < 1e-12);
    assert!((width["limit"].as_f64().unwrap() - limit).abs() < 1e-12);
    assert_eq!(&width["source_refs"], sources);
    for key in ["minimum_edge_clearance", "minimum_tool_hole", "minimum_annular_ring", "maximum_via_aspect_ratio"]
    {
        let check = checks.iter().find(|row| row["rule"] == key).unwrap();
        assert_eq!(check["status"], "not_evaluated");
        assert_eq!(check.get("limit"), Some(&Value::Null));
    }
    assert_eq!(report["manufacturing_verified"], false);
}

/// @brief 동일한 합성 도체에 조건만 바꿔 적용하고 재열기 및 요청 재전송 후 두 원본을 확인한다.
#[test]
fn coil_limits_keep_process_sources_without_certifying_an_order()
{
    let mut original = super::initial();
    original["geometry"][0]["width"]["value_si"] = json!(0.0002);
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("코일 조건 대조");
    let mut project = Project::create(&path, &original).unwrap();
    let initial = project.head();
    let masked = "FB041 Trace coils 2026-11-11 · 1 oz · ENIG · 마스크 피복";
    let bare = "FB041 Trace coils 2026-11-11 · 1 oz · ENIG · 마스크 미피복";
    let first = project.apply_desktop_manufacturing(initial, None, Uuid::new_v4(), &coil_limits("0.15"), masked).unwrap();
    let profile = first.changed_ids[0];
    let before = first.new_revision;
    project.save(before).unwrap();
    let old = project.read_revision(before).unwrap();
    let masked_refs = json!([format!("사용자 변경 사유: {masked}")]);
    let first_report = project.desktop_check_saved_manufacturing(before, profile, "all").unwrap();
    verify_width(&first_report, "passed", 0.15, &masked_refs);
    assert_eq!(first_report["status"], "not_evaluated");
    let unknown = json!({"minimum_finished_hole.mode": "value", "minimum_finished_hole.value": "0.2"});
    assert!(project.apply_desktop_manufacturing(before, Some(profile), Uuid::new_v4(), &unknown, bare).is_err());
    assert_eq!(project.head(), before);
    let command = Uuid::new_v4();
    let second = project.apply_desktop_manufacturing(before, Some(profile), command, &coil_limits("0.25"), bare).unwrap();
    assert_eq!(project.saved_revision(), before);
    assert_eq!(project.desktop_check_saved_manufacturing(before, profile, "all").unwrap(), first_report);
    project.save(second.new_revision).unwrap();
    drop(project);

    let mut project = Project::open(&path).unwrap();
    let replay = project.apply_desktop_manufacturing(before, Some(profile), command, &coil_limits("0.25"), bare).unwrap();
    assert_eq!(replay, second);
    assert_eq!(project.history_status().undo_count, 2);
    assert_eq!(project.read_revision(initial).unwrap(), original);
    assert_eq!(project.read_revision(before).unwrap(), old);
    let saved = project.read_revision(second.new_revision).unwrap();
    let current = &saved["manufacturing_profiles"][0];
    let refs = json!([format!("사용자 변경 사유: {masked}"), format!("사용자 변경 사유: {bare}")]);
    assert_eq!(current["id"], json!(profile));
    assert_eq!(current["source_refs"], refs);
    for key in ["minimum_width", "minimum_clearance"]
    {
        assert_eq!(current["rules"][key]["source_refs"], refs);
        assert_eq!(old["manufacturing_profiles"][0]["rules"][key]["source_refs"], masked_refs);
    }
    assert_eq!(current["rules"]["minimum_tool_hole"]["source_refs"], json!([]));
    for key in ["stackup", "geometry", "extensions", "materials"]
    {
        assert_eq!(saved[key], original[key]);
    }
    let report = project.desktop_check_saved_manufacturing(second.new_revision, profile, "all").unwrap();
    verify_width(&report, "failed", 0.25, &refs);
    let history = project.desktop_rule_history().unwrap();
    assert_eq!(history.len(), 2);
    for (entry, expected) in history.iter().zip([&first_report, &report])
    {
        assert_eq!(entry["kind"], "manufacturing");
        assert_eq!(entry["scope"]["manufacturing_profile_id"], json!(profile));
        assert_eq!(project.desktop_rule_report(entry["report_id"].as_str().unwrap()).unwrap(), *expected);
    }
    assert_eq!(report["status"], "failed");
    assert!(project.desktop_check_saved_manufacturing(before, profile, "all").is_err());
}

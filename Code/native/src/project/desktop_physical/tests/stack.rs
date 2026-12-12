//! @brief 기본 적층의 단면 계산, 미정값과 개정 이력을 검증한다.

use super::*;

/// @brief 단일 적층 레코드의 변경 사유와 검토 입력을 구성한다.
fn stack_edit(nominal: &str, scope: &str) -> Value
{
    json!({
        "section": "stack",
        "record_id": null,
        "operation": "set",
        "changes": {"nominal": nominal, "scope": scope},
        "reason": "기판 두께 검토",
    })
}

/// @brief 미정 두께는 합계와 차이에서 영으로 변환되지 않으며 검토만으로 개정이나 영수증을 만들지 않는다.
#[test]
fn stack_preview_preserves_missing_values_and_original_revision()
{
    let folder = tempfile::tempdir().unwrap();
    let source = initial();
    let project = Project::create(&folder.path().join("기판 검토"), &source).unwrap();
    let initial_id = project.head();
    let before = project.desktop_physical_setup(initial_id, "stack", None, false).unwrap();
    assert_eq!(before["exists"], false);
    assert_eq!(before["fields"][0]["key"], "nominal");
    assert_eq!(before["fields"][0]["value"], "");
    assert_eq!(before["fields"][0]["original"]["status"], "missing");
    assert_eq!(before["stack_review"]["rows"][0]["thickness"], Value::Null);
    let edit = stack_edit("1.6", "base");
    let preview = project.preview_desktop_stack(initial_id, &edit["changes"], "기판 두께 검토").unwrap();
    assert_eq!(preview["fields"][0]["value"], "1.6");
    assert_eq!(preview["fields"][1]["value"], "base");
    assert_eq!(preview["source_refs"][0], "사용자 변경 사유: 기판 두께 검토");
    for field in ["base_si", "base_sum_si", "base_extent_si", "full_extent_si", "nominal_difference_si"]
    {
        assert_eq!(preview["stack_review"].get(field), Some(&Value::Null));
    }
    assert!(project.preview_desktop_stack(initial_id, &json!({"nominal": "-2"}), "음수 입력").is_err());
    assert!(project.preview_desktop_stack(initial_id, &edit["changes"], " ").is_err());
    assert!(project.desktop_physical_setup(initial_id, "stack", Some(Uuid::new_v4()), false).is_err());
    assert_eq!(project.desktop_physical_setup(initial_id, "stack", None, false).unwrap(), before);
    assert_eq!(project.read_revision(initial_id).unwrap(), source);
    assert_eq!(project.head(), initial_id);
    assert_eq!(project.saved_revision(), initial_id);
    assert_eq!(project.history_status().undo_count, 0);
    assert!(project.state.receipts.is_empty());
    assert!(project.state.epoch.is_none());
}

/// @brief 한 개정에만 적용한 뒤 저장·재열기·재전송·충돌·실행 취소·다시 실행을 확인한다.
#[test]
fn stack_edit_replays_after_save_and_retains_prior_result_on_undo()
{
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("적층 왕복");
    let source = initial();
    let mut project = Project::create(&path, &source).unwrap();
    let initial_id = project.head();
    let command = Uuid::new_v4();
    let edit = stack_edit("1.6", "base");
    let preview = project.preview_desktop_stack(initial_id, &edit["changes"], "기판 두께 검토").unwrap();
    let applied = project.apply_desktop_physical_setup(initial_id, command, &edit).unwrap();
    assert_eq!(project.head(), applied.new_revision);
    assert_eq!(project.saved_revision(), initial_id);
    assert_eq!(project.history_status().undo_count, 1);
    let current = project.desktop_physical_setup(applied.new_revision, "stack", None, false).unwrap();
    assert_eq!(current["stack_review"], preview["stack_review"]);
    assert_eq!(current["fields"], preview["fields"]);
    assert_eq!(current["source_refs"], preview["source_refs"]);
    let edited = project.read_revision(applied.new_revision).unwrap();
    let key = physical_setup::KEY;
    assert_eq!(edited["extensions"][key]["stack"]["nominal"]["value_si"], 0.0016);
    assert_eq!(edited["stackup"], source["stackup"]);
    assert_eq!(edited["extensions"]["rfad.network-library"], source["extensions"]["rfad.network-library"]);
    project.save(applied.new_revision).unwrap();
    drop(project);

    let mut project = Project::open(&path).unwrap();
    assert_eq!(project.saved_revision(), applied.new_revision);
    assert_eq!(project.apply_desktop_physical_setup(initial_id, command, &edit).unwrap(), applied);
    assert!(project.apply_desktop_physical_setup(initial_id, command, &stack_edit("1.8", "base")).is_err());
    assert!(project.apply_desktop_physical_setup(initial_id, Uuid::new_v4(), &edit).is_err());
    assert!(project.desktop_physical_setup(initial_id, "stack", None, false).is_err());
    assert!(project.preview_desktop_stack(initial_id, &edit["changes"], "오래된 검토").is_err());
    assert_eq!(project.history_status().undo_count, 1);
    assert_eq!(project.head(), applied.new_revision);
    assert_eq!(project.read_revision(initial_id).unwrap(), source);
    let undone = project.undo(&history_request(applied.new_revision)).unwrap();
    assert_eq!(project.read_revision(undone.new_revision).unwrap()["extensions"], source["extensions"]);
    assert_eq!(project.saved_revision(), applied.new_revision);
    let redone = project.redo(&history_request(undone.new_revision)).unwrap();
    assert_eq!(project.read_revision(redone.new_revision).unwrap()["extensions"], edited["extensions"]);
    assert_eq!(project.read_revision(applied.new_revision).unwrap(), edited);
}

/// @brief 기본 층과 표면층의 실두께를 분리하고 선택한 범위에 대해서만 명목 차이를 계산한다.
#[test]
fn stack_review_distinguishes_base_and_surface_extent()
{
    let folder = tempfile::tempdir().unwrap();
    let mut source = initial();
    source["stackup"][0]["z_min"]["value_si"] = json!(0.0);
    source["stackup"][0]["z_min"]["status"] = json!("user_entered");
    source["stackup"][0]["thickness"]["value_si"] = json!(0.000035);
    source["stackup"][0]["thickness"]["status"] = json!("user_entered");
    let mut project = Project::create(&folder.path().join("표면층 단면"), &source).unwrap();
    let surface = json!({
        "section": "surface",
        "record_id": null,
        "operation": "set",
        "changes": {"name": "상면 마스크", "thickness": "0.015", "offset": "0"},
        "reason": "표면층 검토",
    });
    let first = project.apply_desktop_physical_setup(project.head(), Uuid::new_v4(), &surface).unwrap();
    let revision = first.new_revision;
    let base = project.preview_desktop_stack(revision, &stack_edit("0.05", "base")["changes"], "기본").unwrap();
    let full = project.preview_desktop_stack(revision, &stack_edit("0.05", "with_surfaces")["changes"], "전체").unwrap();
    let section = &base["stack_review"];
    assert_eq!(section["rows"][0]["z_min"], 0.0);
    assert_eq!(section["rows"][0]["z_max"], 0.000035);
    assert_eq!(section["base_sum_si"], 0.000035);
    assert_eq!(section["base_extent_si"], 0.000035);
    assert!((section["full_extent_si"].as_f64().unwrap() - 0.000050).abs() < 1e-15);
    assert!((section["nominal_difference_si"].as_f64().unwrap() + 0.000015).abs() < 1e-15);
    assert!(full["stack_review"]["nominal_difference_si"].as_f64().unwrap().abs() < 1e-15);
    assert_eq!(project.head(), revision);
    assert_eq!(project.history_status().undo_count, 1);
}

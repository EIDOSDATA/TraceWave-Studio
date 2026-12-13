//! @brief 도체 이름 변경 전후의 통합 검사에서 같은 도형 ID와 각 저장 시점의 이름을 대조한다.

use serde_json::{Value, json};
use std::{fs, path::PathBuf};
use tracewave_core::{Error, Project};
use uuid::Uuid;

/// @brief 시험이 생성한 독립 프로젝트만 닫힌 뒤 회수한다.
struct Folder(PathBuf);

impl Drop for Folder
{
    fn drop(&mut self)
    {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// @brief 검사 표와 2D 도체 선택에 쓰는 두 이름 목록이 같은 고유 ID를 참조한다.
fn verify_label(report: &Value, id: Uuid, name: &str)
{
    let key = id.to_string();
    assert_eq!(report["object_labels"][&key], name);
    assert_eq!(report["conductor_labels"][&key], name);
    assert!(report["checks"].as_array().unwrap().iter().any(|row|
    {
        row["rule"] == "board_containment" && row["object_ids"] == json!([id])
    }));
}

/// @brief 미저장 검사를 차단하고 저장·재열기·같은 명령 재전송 뒤에도 과거 보고서와 원본 출처를 보존한다.
#[test]
fn renamed_conductor_keeps_original_labels_in_saved_rule_reports()
{
    let original: Value = serde_json::from_slice(include_bytes!("../../../../tests/fixtures/initial.json")).unwrap();
    let id: Uuid = serde_json::from_value(original["geometry"][0]["id"].clone()).unwrap();
    let root = std::env::temp_dir().join(format!("tracewave-rename-{}", Uuid::new_v4()));
    fs::create_dir(&root).unwrap();
    let folder = Folder(root);
    let path = folder.0.join("도체 이름");
    let mut project = Project::create(&path, &original).unwrap();
    let first = project.saved_revision();
    let (before, _) = project.desktop_check_saved_design_rules(first, None, "all").unwrap();
    let entries = project.desktop_rule_history().unwrap();
    let prior_id = entries[0]["report_id"].as_str().unwrap();
    let prior_file = path.join("rule-reports").join(format!("{prior_id}.json"));
    let bytes = fs::read(&prior_file).unwrap();
    let command = Uuid::new_v4();
    let name = "입력 급전선";
    let receipt = project.apply_desktop_object_name(first, command, "geometry", id, name).unwrap();
    let saved = receipt.new_revision;
    assert_eq!(project.saved_revision(), first);
    assert!(project.desktop_check_saved_design_rules(saved, None, "all").is_err());
    assert_eq!(project.desktop_rule_history().unwrap(), entries);
    project.save(saved).unwrap();
    drop(project);

    let mut project = Project::open(&path).unwrap();
    assert_eq!(project.apply_desktop_object_name(first, command, "geometry", id, name).unwrap(), receipt);
    let conflict = project.apply_desktop_object_name(first, command, "geometry", id, "다른 이름");
    assert!(matches!(conflict, Err(Error::IdempotencyConflict(_))));
    assert_eq!(project.head(), saved);
    assert_eq!(project.history_status().undo_count, 1);
    assert_eq!(project.desktop_rename_target(saved, "geometry", Some(id)).unwrap()["label"], name);
    assert_eq!(project.read_revision(first).unwrap(), original);
    let current = project.read_revision(saved).unwrap();
    let mut expected = original.clone();
    expected["geometry"][0]["name"] = json!(name);
    expected["revision_id"] = json!(saved);
    expected["parent_revision_ids"] = json!([first]);
    expected["metadata"]["modified_at"] = current["metadata"]["modified_at"].clone();
    assert_eq!(current, expected);

    let (after, _) = project.desktop_check_saved_design_rules(saved, None, "all").unwrap();
    let history = project.desktop_rule_history().unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0], entries[0]);
    let (past, _) = project.desktop_saved_rule_results(prior_id).unwrap();
    let (latest, _) = project.desktop_saved_rule_results(history[1]["report_id"].as_str().unwrap()).unwrap();
    assert_eq!(past, before);
    assert_eq!(latest, after);
    verify_label(&past, id, original["geometry"][0]["name"].as_str().unwrap());
    verify_label(&latest, id, name);
    assert_eq!(fs::read(prior_file).unwrap(), bytes);
}

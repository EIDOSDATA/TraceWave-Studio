//! @brief 도체 이름 변경 전후의 통합 검사에서 같은 도형 ID와 각 저장 시점의 이름을 대조한다.

use serde_json::{Value, json};
use std::{fs, path::PathBuf};
use tracewave_core::{Error, Project};
use uuid::Uuid;
use super::{PendingName, departure::previous_name};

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

/// @brief 임시로 표시한 기판 01과 사용자가 실제로 저장한 같은 이름을 변경표에서 구별한다.
#[test]
fn board_review_keeps_the_origin_of_the_display_name()
{
    let root = std::env::temp_dir().join(format!("tracewave-board-name-{}", Uuid::new_v4()));
    fs::create_dir(&root).unwrap();
    let folder = Folder(root);
    for temporary in [true, false]
    {
        let mut original: Value = serde_json::from_slice(include_bytes!("../../../../tests/fixtures/initial.json")).unwrap();
        if temporary
        {
            original["board"].as_object_mut().unwrap().remove("name");
        }
        let path = folder.0.join(format!("기판-{temporary}"));
        let mut project = Project::create(&path, &original).unwrap();
        let saved = project.saved_revision();
        let target = project.desktop_rename_target(saved, "board", None).unwrap();
        let id = serde_json::from_value(target["id"].clone()).unwrap();
        let label = target["label"].as_str().unwrap();
        assert_eq!(label, "기판 01");
        let before = previous_name(label, target["name_state"] == "temporary");
        let name = "채택 사본 기판 60";
        let receipt = project.apply_desktop_object_name(saved, Uuid::new_v4(), "board", id, name).unwrap();
        let pending = PendingName::new(saved, receipt.new_revision, id, ("기판 이름".to_owned(), before, name.to_owned()));
        let (title, rows, error) = pending.review(project.saved_revision(), project.head()).unwrap();
        assert_eq!(title, "기판 이름");
        assert_eq!(pending.current_object(saved, project.head()), Some(id));
        assert_eq!(rows.len(), 1);
        if temporary
        {
            assert_eq!(rows[0].1, "이름 미지정 · 임시 표시 기판 01");
        }
        else
        {
            assert_eq!(rows[0].1, "기판 01");
        }
        assert_eq!(rows[0].2, project.read_revision(project.head()).unwrap()["board"]["name"]);
        assert!(error.is_none());
        project.save(receipt.new_revision).unwrap();
        assert!(pending.review(project.saved_revision(), project.head()).is_none());
        assert_eq!(project.history_status().undo_count, 1);
        assert_eq!(project.read_revision(saved).unwrap(), original);
    }
}

/// @brief 이전 저장 개정이나 현재 적용 개정 중 하나만 달라져도 다른 편집에 이름 변경을 재사용하지 않는다.
#[test]
fn name_review_matches_both_revisions()
{
    let saved = Uuid::new_v4();
    let head = Uuid::new_v4();
    let row = ("도체 이름".to_owned(), "급전선".to_owned(), "입력 급전선".to_owned());
    let pending = PendingName::new(saved, head, Uuid::new_v4(), row.clone());
    assert_eq!(pending.review(saved, head).unwrap().1, vec![row]);
    assert!(pending.review(Uuid::new_v4(), head).is_none());
    assert!(pending.review(saved, Uuid::new_v4()).is_none());
    assert!(pending.review(head, head).is_none());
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

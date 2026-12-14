//! @brief 목표 제약 화면이 재검사 없이 기존 프로젝트의 검사 원문을 복원하는지 확인한다.

use super::{CheckHistory, Project, Uuid, Value, json};
use std::{fs, path::PathBuf};

mod integrated;
mod manufacturing;

/// @brief 시험이 만든 독립 폴더만 회수한다.
struct Folder(PathBuf);

impl Drop for Folder
{
    fn drop(&mut self)
    {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// @brief 30 mm 기판에 독립 목표를 생성한다.
fn sample() -> (Folder, Project, Uuid)
{
    let path = std::env::temp_dir().join(format!("tracewave-target-{}", Uuid::new_v4()));
    fs::create_dir(&path).unwrap();
    let folder = Folder(path);
    let mut document: Value = serde_json::from_slice(include_bytes!("../../../../../tests/fixtures/initial.json")).unwrap();
    document["board"]["outline"]["width"]["value_si"] = json!(0.03);
    let mut project = Project::create(&folder.0.join("project"), &document).unwrap();
    let receipt = project.create_desktop_target(project.head(), Uuid::new_v4(),
        Some("lorawan-eu868/0.1"), &json!({}), "검사 이력 대조").unwrap();
    let target = serde_json::from_value(receipt["target_id"].clone()).unwrap();
    project.save(project.head()).unwrap();
    (folder, project, target)
}

/// @brief 저장과 명시적 검사 사이의 상태를 구분하기 위해 한계만 저장한다.
fn save_width(project: &mut Project, target: Uuid, width: &str) -> Uuid
{
    let changes = json!({
        "board_width_max.mode":"value", "board_width_max.value":width,
        "board_height_max.mode":"missing", "board_thickness_max.mode":"missing"
    });
    let receipt = project.apply_desktop_target_constraints(project.saved_revision(), target, Uuid::new_v4(),
        &changes, "기판 크기 한계 수정").unwrap();
    project.save(receipt.new_revision).unwrap();
    receipt.new_revision
}

/// @brief 저장한 두 검사와 동일 범위의 통합 검사를 섞지 않고 개정별 순서와 선택을 복원한다.
#[test]
fn selected_target_history_reopens_in_original_order_without_rechecking()
{
    let (folder, mut project, target) = sample();
    let empty = CheckHistory::open(&project, target);
    assert_eq!(empty.position(), (0, 0));
    assert!(empty.report.is_none() && empty.warning.is_none());
    let first = save_width(&mut project, target, "29");
    let failed = project.desktop_check_saved_target_constraints(first, target).unwrap();
    let second = save_width(&mut project, target, "31");
    let stale = CheckHistory::open(&project, target);
    assert_eq!(stale.report.as_ref(), Some(&failed));
    assert_ne!(failed["revision_id"], json!(second));
    let passed = project.desktop_check_saved_target_constraints(second, target).unwrap();
    project.desktop_check_saved_design_rules(second, Some(target), "all").unwrap();
    let path = folder.0.join("project");
    let state = fs::read(path.join("state.json")).unwrap();
    let index = fs::read(path.join("rule-reports/index.json")).unwrap();
    drop(project);

    let project = Project::open(&path).unwrap();
    assert!(CheckHistory::open(&project, Uuid::new_v4()).report.is_none());
    let mut history = CheckHistory::open(&project, target);
    assert_eq!(history.position(), (1, 2));
    assert_eq!(history.report.as_ref(), Some(&passed));
    let current_id = history.report_id().unwrap().to_owned();
    assert!(!history.move_from(&project, &current_id, 2));
    assert!(history.move_from(&project, &current_id, 0));
    assert_eq!(history.report.as_ref(), Some(&failed));
    assert!(!history.move_from(&project, &current_id, 1));
    let prior_id = history.report_id().unwrap().to_owned();
    assert!(history.move_from(&project, &prior_id, 1));
    assert_eq!(history.report.as_ref(), Some(&passed));
    assert_eq!(project.desktop_check_saved_target_constraints(second, target).unwrap(), passed);
    assert_eq!(CheckHistory::open(&project, target).position(), (1, 2));
    assert_eq!(fs::read(path.join("state.json")).unwrap(), state);
    assert_eq!(fs::read(path.join("rule-reports/index.json")).unwrap(), index);
}

/// @brief 손상된 현재 원문은 경고로 표시하고 이전 검사 탐색과 입력 편집은 계속 허용한다.
#[test]
fn invalid_history_does_not_substitute_another_result_or_block_edits()
{
    let (folder, mut project, target) = sample();
    let first = save_width(&mut project, target, "29");
    let previous = project.desktop_check_saved_target_constraints(first, target).unwrap();
    let second = save_width(&mut project, target, "31");
    project.desktop_check_saved_target_constraints(second, target).unwrap();
    let reports = folder.0.join("project/rule-reports");
    let entries = project.desktop_rule_history().unwrap();
    let id = entries[1]["report_id"].as_str().unwrap();
    let file = reports.join(format!("{id}.json"));
    fs::write(&file, b"{}").unwrap();
    let mut history = CheckHistory::open(&project, target);
    assert_eq!(history.position(), (1, 2));
    assert!(history.report.is_none() && history.warning.is_some());
    history.select(&project, 0);
    assert_eq!(history.report.as_ref(), Some(&previous));
    assert!(history.warning.is_none());
    assert_eq!(fs::read(&file).unwrap(), b"{}");
    fs::remove_file(&file).unwrap();
    history.select(&project, 1);
    assert!(history.report.is_none() && history.warning.is_some());
    let index = reports.join("index.json");
    let mut data: Value = serde_json::from_slice(&fs::read(&index).unwrap()).unwrap();
    data["project_id"] = json!(Uuid::new_v4());
    fs::write(&index, serde_json::to_vec(&data).unwrap()).unwrap();
    let foreign = CheckHistory::open(&project, target);
    assert!(foreign.report.is_none() && foreign.warning.is_some());
    assert_ne!(save_width(&mut project, target, "32"), second);
}

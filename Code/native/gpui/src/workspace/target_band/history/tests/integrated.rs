//! @brief 통합 검사에서 선택한 보고서와 그 저장 개정의 편집 경로를 함께 복원한다.

use super::{CheckHistory, Project, Uuid, Value, fs, json, sample, save_width};

/// @brief 한 기판의 여러 목표를 개별 검사한 이력과 전체 목표를 검사한 이력을 구분한다.
#[test]
fn integrated_history_filters_target_sets_inclusions_and_check_kinds()
{
    let (folder, mut project, first) = sample();
    let receipt = project.create_desktop_target(project.head(), Uuid::new_v4(),
        Some("wifi-americas-centers/0.1"), &json!({}), "추가 목표").unwrap();
    let second: Uuid = serde_json::from_value(receipt["target_id"].clone()).unwrap();
    project.save(project.head()).unwrap();
    let revision = save_width(&mut project, first, "29");
    project.desktop_check_saved_target_constraints(revision, first).unwrap();
    let scopes = [
        (Some(first), "all"), (Some(first), "em"), (Some(first), "export"),
        (Some(second), "all"), (None, "all"),
    ];
    let originals = scopes.map(|(target, inclusion)|
    {
        project.desktop_check_saved_design_rules(revision, target, inclusion).unwrap().0
    });
    assert_eq!(originals[4]["scope"]["target_ids"].as_array().unwrap().len(), 2);
    drop(project);

    let project = Project::open(&folder.0.join("project")).unwrap();
    for ((target, inclusion), original) in scopes.into_iter().zip(&originals)
    {
        let history = CheckHistory::integrated(&project, target, inclusion);
        assert_eq!(history.position(), (0, 1));
        assert_eq!(history.report.as_ref(), Some(original));
        assert!(history.evidence.is_some() && history.warning.is_none());
    }
    let empty = CheckHistory::integrated(&project, Some(second), "em");
    assert_eq!(empty.position(), (0, 0));
    assert!(empty.report.is_none() && empty.evidence.is_none() && empty.warning.is_none());
}

/// @brief 목표가 없을 때도 같은 범위로 실행한 기대 연결 검사를 통합 결과에 포함하지 않는다.
#[test]
fn integrated_history_supports_projects_without_targets()
{
    let (_folder, mut project, target) = sample();
    let initial = project.saved_revision();
    project.desktop_check_saved_design_rules(initial, None, "all").unwrap();
    project.remove_desktop_target(project.head(), target, Uuid::new_v4(), "목표 없는 기판").unwrap();
    let revision = project.head();
    project.save(revision).unwrap();
    project.desktop_check_saved_connections(revision, "all").unwrap();
    let (original, _) = project.desktop_check_saved_design_rules(revision, None, "all").unwrap();
    assert_eq!(original["scope"]["target_ids"], json!([]));
    let history = CheckHistory::integrated(&project, None, "all");
    assert_eq!(history.position(), (0, 1));
    assert_eq!(history.report.as_ref(), Some(&original));
    assert!(history.evidence.as_ref().unwrap().is_empty());
}

/// @brief 목표 하나를 검사한 원문에서 기판 폭 판정과 편집 경로의 공통 식별자를 찾는다.
fn width_id<'a>(report: &'a Value, status: &str) -> &'a str
{
    let row = report["checks"].as_array().unwrap().iter().find(|row| row["rule"] == "board_width_max").unwrap();
    assert_eq!(row["status"], status);
    row["id"].as_str().unwrap()
}

/// @brief 재열기와 이전·다음 이동 때 입력 맵까지 교체하고 과거 경로의 현재 개정 접근을 거부한다.
#[test]
fn integrated_history_switches_revision_bound_inputs_without_rechecking()
{
    let (folder, mut project, target) = sample();
    let first = save_width(&mut project, target, "29");
    let (before, _) = project.desktop_check_saved_design_rules(first, Some(target), "all").unwrap();
    let old_id = width_id(&before, "failed");
    let saved = save_width(&mut project, target, "31");
    let previous = CheckHistory::integrated(&project, Some(target), "all");
    assert_eq!(previous.report.as_ref(), Some(&before));
    let (after, _) = project.desktop_check_saved_design_rules(saved, Some(target), "all").unwrap();
    let new_id = width_id(&after, "passed");
    let path = folder.0.join("project");
    let state = fs::read(path.join("state.json")).unwrap();
    let index = fs::read(path.join("rule-reports/index.json")).unwrap();
    drop(project);

    let project = Project::open(&path).unwrap();
    let mut history = CheckHistory::integrated(&project, Some(target), "all");
    assert_eq!(history.position(), (1, 2));
    assert_eq!(history.report.as_ref(), Some(&after));
    let current = history.evidence.as_ref().unwrap();
    assert!(!current.contains_key(old_id));
    assert_eq!(current[new_id].field(), "board_width_max");
    assert!(project.desktop_rule_quantity_fields(saved, current[new_id]).is_ok());
    history.select(&project, 0);
    assert_eq!(history.report.as_ref(), Some(&before));
    let past = history.evidence.as_ref().unwrap();
    assert!(!past.contains_key(new_id));
    assert_eq!(past[old_id].field(), "board_width_max");
    assert!(project.desktop_rule_quantity_fields(saved, past[old_id]).is_err());
    history.select(&project, 1);
    assert_eq!(history.report.as_ref(), Some(&after));
    assert!(history.evidence.as_ref().unwrap().contains_key(new_id));
    assert_eq!(project.desktop_check_saved_design_rules(saved, Some(target), "all").unwrap().0, after);
    assert_eq!(fs::read(path.join("state.json")).unwrap(), state);
    assert_eq!(fs::read(path.join("rule-reports/index.json")).unwrap(), index);
}

/// @brief 원문이 손상된 위치에서는 직전 입력 맵을 지우고 온전한 이웃으로 돌아갈 수 있다.
#[test]
fn integrated_history_clears_inputs_and_warning_when_crossing_a_damaged_report()
{
    let (folder, mut project, target) = sample();
    let first = save_width(&mut project, target, "29");
    project.desktop_check_saved_design_rules(first, Some(target), "export").unwrap();
    let second = save_width(&mut project, target, "31");
    let (current, _) = project.desktop_check_saved_design_rules(second, Some(target), "export").unwrap();
    let entries = project.desktop_rule_history().unwrap();
    let id = entries[0]["report_id"].as_str().unwrap();
    let file = folder.0.join("project/rule-reports").join(format!("{id}.json"));
    fs::write(&file, b"{}").unwrap();
    let mut history = CheckHistory::integrated(&project, Some(target), "export");
    assert_eq!(history.position(), (1, 2));
    assert!(history.evidence.is_some());
    history.select(&project, 0);
    assert_eq!(history.position(), (0, 2));
    assert!(history.warning.is_some() && history.report.is_none() && history.evidence.is_none());
    history.select(&project, 1);
    assert!(history.warning.is_none());
    assert_eq!(history.report.as_ref(), Some(&current));
    assert!(history.evidence.as_ref().unwrap().contains_key(width_id(&current, "passed")));
    assert_eq!(fs::read(file).unwrap(), b"{}");
}

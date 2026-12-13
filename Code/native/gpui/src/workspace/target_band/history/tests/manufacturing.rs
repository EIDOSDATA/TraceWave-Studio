//! @brief 제조 검사 이력을 규칙·도체 범위·저장 개정별로 복원하고 원문을 대조한다.

use super::{CheckHistory, Project, Uuid, Value, fs, json, sample};

/// @brief 동일 기판에 서로 다른 외곽 거리 한계를 가진 제조 규칙을 저장한다.
fn create_profile(project: &mut Project, name: &str, limit: &str) -> Uuid
{
    let values = json!({
        "name":name, "version":"초안",
        "minimum_edge_clearance.mode":"value", "minimum_edge_clearance.value":limit
    });
    let receipt = project.apply_desktop_manufacturing(project.saved_revision(), None, Uuid::new_v4(),
        &values, "외곽 거리 지정").unwrap();
    project.save(receipt.new_revision).unwrap();
    receipt.changed_ids[0]
}

/// @brief 같은 저장 개정과 도체를 사용해도 규칙과 검사 범위가 다른 원문은 섞이지 않는다.
#[test]
fn manufacturing_history_separates_profiles_and_inclusion_scopes()
{
    let (folder, mut project, _) = sample();
    let first = create_profile(&mut project, "제조 규칙 A", "1");
    let second = create_profile(&mut project, "제조 규칙 B", "0.5");
    let revision = project.saved_revision();
    let scopes = ["all", "em", "export"];
    let reports = scopes.map(|scope| project.desktop_check_saved_manufacturing(revision, first, scope).unwrap());
    let other = project.desktop_check_saved_manufacturing(revision, second, "all").unwrap();
    assert_eq!(reports[0]["rule_counts"]["minimum_edge_clearance"]["failed"], 1);
    assert_eq!(other["rule_counts"]["minimum_edge_clearance"]["passed"], 1);
    drop(project);

    let project = Project::open(&folder.0.join("project")).unwrap();
    for (scope, expected) in scopes.into_iter().zip(&reports)
    {
        let history = CheckHistory::manufacturing(&project, first, scope);
        assert_eq!(history.position(), (0, 1));
        assert_eq!(history.report.as_ref(), Some(expected));
    }
    let selected = CheckHistory::manufacturing(&project, second, "all");
    assert_eq!(selected.position(), (0, 1));
    assert_eq!(selected.report.as_ref(), Some(&other));
    let empty = CheckHistory::manufacturing(&project, second, "em");
    assert_eq!(empty.position(), (0, 0));
    assert!(empty.report.is_none() && empty.warning.is_none());
}

/// @brief 도체 끝의 검사 위치와 당시 자료 개정·한계는 현재 표시 단위와 무관하게 원문을 따른다.
fn verify_edge(report: &Value, version: &str, limit_mm: f64, status: &str)
{
    let row = report["checks"].as_array().unwrap().iter()
        .find(|row| row["rule"] == "minimum_edge_clearance").unwrap();
    assert_eq!(row["details"]["version"], version);
    assert_eq!(row["status"], status);
    assert_eq!(row["unit"], "mm");
    assert!((row["limit"].as_f64().unwrap() - limit_mm).abs() < 1e-12);
    assert!((row["measured"].as_f64().unwrap() - 0.75).abs() < 1e-12);
    assert!((row["location_mm"][0].as_f64().unwrap() - 0.75).abs() < 1e-12);
    assert!((row["location_mm"][1].as_f64().unwrap() - 2.0).abs() < 1e-12);
}

/// @brief 1 mm에서 500 um로 고친 뒤 이전 위반과 현재 만족을 왕복해도 재검사가 이력을 늘리지 않는다.
#[test]
fn manufacturing_history_keeps_limits_locations_and_saved_units_after_reopen()
{
    let (folder, mut project, _) = sample();
    let profile = create_profile(&mut project, "외곽 거리", "1");
    let first = project.saved_revision();
    let before = project.desktop_check_saved_manufacturing(first, profile, "all").unwrap();
    let changes = json!({
        "version":"수정안", "minimum_edge_clearance.value":"500", "minimum_edge_clearance.unit":"um"
    });
    let edit = project.apply_desktop_manufacturing(first, Some(profile), Uuid::new_v4(),
        &changes, "외곽 거리 조정").unwrap();
    let saved = edit.new_revision;
    project.save(saved).unwrap();
    let stale = CheckHistory::manufacturing(&project, profile, "all");
    assert_eq!(stale.report.as_ref(), Some(&before));
    let after = project.desktop_check_saved_manufacturing(saved, profile, "all").unwrap();
    let path = folder.0.join("project");
    let state = fs::read(path.join("state.json")).unwrap();
    let index = fs::read(path.join("rule-reports/index.json")).unwrap();
    drop(project);

    let project = Project::open(&path).unwrap();
    for (revision, unit) in [(first, "mm"), (saved, "um")]
    {
        let document = project.read_revision(revision).unwrap();
        assert_eq!(document["manufacturing_profiles"][0]["rules"]["minimum_edge_clearance"]["display_unit"], unit);
    }
    let mut history = CheckHistory::manufacturing(&project, profile, "all");
    assert_eq!(history.position(), (1, 2));
    verify_edge(history.report.as_ref().unwrap(), "수정안", 0.5, "passed");
    history.select(&project, 0);
    assert_eq!(history.report.as_ref(), Some(&before));
    verify_edge(history.report.as_ref().unwrap(), "초안", 1.0, "failed");
    history.select(&project, 1);
    assert_eq!(history.report.as_ref(), Some(&after));
    assert_eq!(project.desktop_check_saved_manufacturing(saved, profile, "all").unwrap(), after);
    assert_eq!(fs::read(path.join("state.json")).unwrap(), state);
    assert_eq!(fs::read(path.join("rule-reports/index.json")).unwrap(), index);
}

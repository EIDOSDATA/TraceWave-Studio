//! @brief 30 mm 기판의 한계 수정과 검사 이력의 세션 간 보존을 검증한다.

use super::*;
use crate::{Error, physical_setup};
use std::fs;

/// @brief 두 개정을 같은 기판의 독립 검사로 비교한다.
fn inspect(project: &mut Project, target: Uuid, width: &str) -> Value
{
    let revision = set_limits(project, target, json!({
        "board_width_max.mode":"value", "board_width_max.value": width,
        "board_height_max.mode":"missing", "board_thickness_max.mode":"missing",
    }));
    let before = fs::read(project.root.join("state.json")).unwrap();
    let report = project.desktop_check_saved_target_constraints(revision, target).unwrap();
    assert_eq!(before, fs::read(project.root.join("state.json")).unwrap());
    assert_eq!(report["revision_id"], json!(revision));
    assert_eq!(report["scope"]["target_ids"], json!([target]));
    report
}

/// @brief 재열기 시 과거 검사 원문과 새 판정이 뒤바뀌지 않고 재검사도 중복을 만들지 않는다.
#[test]
fn target_history_reopens_original_measurements_and_paths()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("저장 기판 검사");
    let mut source = initial();
    source["board"]["outline"]["width"]["value_si"] = json!(0.03);
    let (mut project, target) = with_target(&path, &source);
    assert!(project.desktop_rule_history().unwrap().is_empty());
    let original = project.saved_revision();
    let older = inspect(&mut project, target, "29");
    let newer = inspect(&mut project, target, "31");
    let latest = project.saved_revision();
    assert!(project.desktop_check_saved_target_constraints(original, target).is_err());
    assert!(project.desktop_check_saved_target_constraints(latest, Uuid::nil()).is_err());
    let history = project.desktop_rule_history().unwrap();
    assert_eq!(history.len(), 2);
    drop(project);

    let project = Project::open(&path).unwrap();
    assert_eq!(project.desktop_rule_history().unwrap(), history);
    assert_eq!(project.desktop_check_saved_target_constraints(latest, target).unwrap(), newer);
    assert_eq!(project.desktop_rule_history().unwrap(), history);
    for (index, report, status, limit) in [(0, older, "failed", 29.0), (1, newer, "passed", 31.0)]
    {
        let entry = &history[index];
        assert_eq!(entry["kind"], "target");
        let saved = project.desktop_rule_report(entry["report_id"].as_str().unwrap()).unwrap();
        assert_eq!(saved, report);
        assert_eq!(entry["revision_hash"], saved["revision_hash"]);
        let row = check(&saved, "board_width_max", json!([target]));
        assert_eq!(row["field_paths"], json!([format!("targets.{target}.constraints.board_width_max")]));
        assert_eq!(row["status"], status);
        assert_eq!(row["unit"], "mm");
        assert_eq!(row["measured"], 30.0);
        assert_eq!(row["limit"], limit);
        assert_eq!(check(&saved, "board_height_max", json!([target]))["status"], "not_evaluated");
        assert_eq!(check(&saved, "board_diameter_max", json!([target]))["status"], "not_applicable");
    }
    assert_eq!(project.saved_revision(), latest);
    assert_eq!(project.head(), latest);
    assert_eq!(project.read_revision(original).unwrap()["extensions"], source["extensions"]);
}

/// @brief 원문 변조·유실과 목록의 프로젝트 바꿔치기를 검출하며 기존 개정은 계속 읽는다.
#[test]
fn damaged_report_never_replaces_the_original()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("원문 검증");
    let (mut project, target) = with_target(&path, &initial());
    let _ = inspect(&mut project, target, "50");
    let saved = project.saved_revision();
    let history = project.desktop_rule_history().unwrap();
    let id = history[0]["report_id"].as_str().unwrap();
    let folder = path.join("rule-reports");
    let file = folder.join(format!("{id}.json"));
    fs::write(&file, b"{}").unwrap();
    assert!(matches!(project.desktop_rule_report(id), Err(Error::Integrity(_))));
    assert!(matches!(project.desktop_check_saved_target_constraints(saved, target), Err(Error::Integrity(_))));
    assert_eq!(fs::read(&file).unwrap(), b"{}");
    fs::remove_file(&file).unwrap();
    assert!(matches!(project.desktop_rule_report(id), Err(Error::Integrity(_))));
    let index = folder.join("index.json");
    let mut data: Value = serde_json::from_slice(&fs::read(&index).unwrap()).unwrap();
    data["project_id"] = json!(Uuid::new_v4());
    fs::write(index, serde_json::to_vec(&data).unwrap()).unwrap();
    assert!(matches!(project.desktop_rule_history(), Err(Error::Integrity(_))));
    assert_eq!(project.read_revision(saved).unwrap()["revision_id"], json!(saved));
}

/// @brief 기본층 1 mm와 상면 0.1 mm를 합한 두께를 mm 한계와 비교한다.
#[test]
fn surface_extent_uses_the_same_unit_as_board_limits()
{
    let root = tempfile::tempdir().unwrap();
    let mut source = initial();
    let length = |mm: f64| json!({
        "dimension":"length", "display_unit":"mm", "value_si":mm * 0.001,
        "status":"user_entered", "source_refs":["실장 도면"],
    });
    source["stackup"][0]["z_min"] = length(0.0);
    source["stackup"][0]["thickness"] = length(1.0);
    source["extensions"][physical_setup::KEY] = json!({
        "schema":physical_setup::PROFILE, "active_scenario_id":null, "parts":[], "scenarios":[], "stack":null,
        "surfaces":[{
            "id":Uuid::from_u128(2201), "name":"상면 코팅", "kind":"coating", "side":"top", "coverage":"board",
            "visible":true, "include_in_export":false, "include_in_em":false, "material_id":null,
            "offset":length(0.0), "thickness":length(0.1), "openings":[], "source_refs":["표면층 도면"],
        }],
    });
    let (mut project, target) = with_target(&root.path().join("표면층 포함"), &source);
    let revision = set_limits(&mut project, target, json!({
        "board_thickness_max.mode":"value", "board_thickness_max.value":"1.05",
    }));
    let report = project.desktop_check_saved_target_constraints(revision, target).unwrap();
    let row = check(&report, "board_thickness_max", json!([target]));
    assert_eq!(row["unit"], "mm");
    assert_eq!(row["status"], "failed", "{row}");
    assert!((row["measured"].as_f64().unwrap() - 1.1).abs() < 1e-12);
}

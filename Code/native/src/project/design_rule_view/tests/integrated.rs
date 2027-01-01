//! @brief 같은 저장 개정의 검사 범위와 이전 개정의 입력 경로를 교차 검증한다.

use super::*;
use std::fs;

/// @brief 범위별 연결 증거와 네 판정, 행 번호 및 공개 검사 원문을 재열기 전후로 대조한다.
#[test]
fn all_scopes_survive_reopen_without_mutating_public_results()
{
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("통합 검사 범위");
    let (mut project, target) = with_target(&path, &connections::source());
    let revision = set_limits(&mut project, target, json!({
        "board_width_max.mode":"value", "board_width_max.value":"1",
        "board_height_max.mode":"missing"
    }));
    let state = fs::read(path.join("state.json")).unwrap();
    let mut originals = Vec::new();
    for scope in ["all", "em", "export"]
    {
        let request = json!({"inclusion":scope, "target_ids":[target], "manufacturing_profile_id":null});
        let public = project.public_rule_check(revision, &request).unwrap();
        let connections = project.desktop_check_saved_connections(revision, scope).unwrap();
        let (report, fields) = project.desktop_check_saved_design_rules(revision, Some(target), scope).unwrap();
        assert_eq!(report["connection_evidence"], connections["connection_evidence"]);
        for status in ["passed", "failed", "not_evaluated", "not_applicable"]
        {
            assert!(report["counts"][status].as_u64().unwrap() > 0, "{scope} {status}");
        }
        for (name, value) in public.as_object().unwrap()
        {
            assert_eq!(&report[name], value);
        }
        assert!(public.get("connection_evidence").is_none());
        let width = check(&report, "board_width_max", json!([target]));
        assert_eq!(fields[width["id"].as_str().unwrap()].field(), "board_width_max");
        originals.push(report);
    }
    assert_eq!(fs::read(path.join("state.json")).unwrap(), state);
    drop(project);
    let project = Project::open(&path).unwrap();
    let history = project.desktop_rule_history().unwrap();
    assert_eq!(history.len(), 6);
    for (pair, original) in history.chunks_exact(2).zip(originals)
    {
        assert!(project.desktop_saved_rule_results(pair[0]["report_id"].as_str().unwrap()).is_err());
        let summary = &pair[1];
        assert_eq!(summary["kind"], "integrated");
        let scope = summary["scope"]["inclusion"].as_str().unwrap();
        let (saved, _) = project.desktop_saved_rule_results(summary["report_id"].as_str().unwrap()).unwrap();
        assert_eq!(saved, original);
        assert_eq!(project.desktop_check_saved_design_rules(revision, Some(target), scope).unwrap().0, original);
    }
    assert_eq!(project.desktop_rule_history().unwrap(), history);
}

/// @brief 과거 보고서에서 복원한 입력은 새 개정 ID로 바꿔 전달해도 편집할 수 없다.
#[test]
fn an_old_field_cannot_edit_the_same_target_in_a_new_revision()
{
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("이전 검사 입력");
    let mut original = initial();
    original["board"]["outline"]["width"]["value_si"] = json!(0.03);
    let (mut project, target) = with_target(&path, &original);
    let first = set_limits(&mut project, target, json!({
        "board_width_max.mode":"value", "board_width_max.value":"29"
    }));
    let (before, fields) = project.desktop_check_saved_design_rules(first, None, "all").unwrap();
    let old_width = check(&before, "board_width_max", json!([target]));
    assert_eq!(old_width["status"], "failed");
    let key = old_width["id"].as_str().unwrap();
    let command = Uuid::new_v4();
    let reason = "기판 여유 1 mm";
    let receipt = project.apply_desktop_rule_value(first, command, fields[key], "31", reason).unwrap();
    assert!(fields[key].check_value("0.00", "mm").is_err());
    assert!(fields[key].check_value("31", "mm").is_ok());
    let latest = receipt.new_revision;
    assert!(project.desktop_check_saved_design_rules(latest, None, "all").is_err());
    project.save(latest).unwrap();
    let (after, _) = project.desktop_check_saved_design_rules(latest, None, "all").unwrap();
    let new_width = check(&after, "board_width_max", json!([target]));
    assert_eq!(new_width["status"], "passed");
    assert_ne!(old_width["id"], new_width["id"]);
    drop(project);

    let mut project = Project::open(&path).unwrap();
    let history = project.desktop_rule_history().unwrap();
    assert_eq!(history.len(), 2);
    let (past, past_inputs) = project.desktop_saved_rule_results(history[0]["report_id"].as_str().unwrap()).unwrap();
    let (current, current_inputs) = project.desktop_saved_rule_results(history[1]["report_id"].as_str().unwrap()).unwrap();
    assert_eq!((past, current), (before.clone(), after.clone()));
    let archived = past_inputs[key];
    let current = current_inputs[new_width["id"].as_str().unwrap()];
    assert_eq!(archived.field(), current.field());
    assert!(project.desktop_rule_quantity_fields(latest, current).is_ok());
    assert!(project.desktop_rule_quantity_fields(latest, archived).is_err());
    assert!(project.desktop_rule_quantity_fields(first, archived).is_err());
    assert!(project.apply_desktop_rule_value(latest, Uuid::new_v4(), archived, "33", reason).is_err());
    assert_eq!(project.apply_desktop_rule_value(first, command, archived, "31", reason).unwrap(), receipt);
    assert_eq!(project.head(), latest);
    assert_eq!(project.desktop_rule_history().unwrap(), history);
}

/// @brief 단일 수량의 짧은 표시를 열어도 원본은 유지되고 영으로 교정한 명령만 한 번 저장된다.
#[test]
fn clearance_edit_keeps_source_and_replays_the_exact_request()
{
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("통합 간격 표시");
    let mut project = Project::create(&path, &initial()).unwrap();
    let values = json!({
        "name": "제조 간격", "version": "시험 1", "minimum_clearance.mode": "value",
        "minimum_clearance.value": "250", "minimum_clearance.unit": "um"
    });
    let profile = project.apply_desktop_manufacturing(project.head(), None, Uuid::new_v4(), &values, "원본").unwrap();
    let revision = profile.new_revision;
    let id = profile.changed_ids[0];
    project.save(revision).unwrap();
    let original = project.read_revision(revision).unwrap();
    let key = format!("manufacturing_profiles.{id}.rules.minimum_clearance");
    let input = crate::DesktopRuleInput::from_path(&original, &key).unwrap();
    let fields = project.desktop_manufacturing_edit_fields(revision, Some(id)).unwrap();
    let single = project.desktop_rule_quantity_fields(revision, input).unwrap();
    assert!(single.iter().any(|row| row["key"] == "minimum_clearance.value" && row["value"] == "250"));
    let draft = project.desktop_manufacturing_draft_fields(revision, Some(id)).unwrap();
    let mut expected = fields.clone();
    let initial = expected.iter_mut().find(|row| row["key"] == "minimum_clearance.value").unwrap();
    assert_eq!(initial["value"], "250.00000000000003");
    initial["value"] = json!("250");
    assert_eq!(draft, expected);
    assert_eq!(project.desktop_manufacturing_draft_fields(revision, None).unwrap(),
        project.desktop_manufacturing_edit_fields(revision, None).unwrap());
    assert_eq!(project.desktop_manufacturing_edit_fields(revision, Some(id)).unwrap(), fields);
    assert!(input.check_value("-1", "um").is_err());
    assert!(input.check_value("0.00", "um").is_ok());
    let command = Uuid::new_v4();
    let reason = "표시값과 입력 원문 대조";
    let receipt = project.apply_desktop_rule_value(revision, command, input, "0.00", reason).unwrap();
    project.save(receipt.new_revision).unwrap();
    drop(project);
    let mut project = Project::open(&path).unwrap();
    assert_eq!(project.apply_desktop_rule_value(revision, command, input, "0.00", reason).unwrap(), receipt);
    assert!(project.apply_desktop_rule_value(revision, command, input, "0", reason).is_err());
    assert_eq!(project.read_revision(revision).unwrap(), original);
    let saved = project.read_revision(receipt.new_revision).unwrap();
    let profile = saved["manufacturing_profiles"].as_array().unwrap().iter().find(|row| row["id"] == json!(id)).unwrap();
    assert_eq!(profile["rules"]["minimum_clearance"]["value_si"], json!(0.0));
    assert_eq!(profile["rules"]["minimum_clearance"]["display_unit"], "um");
    assert_eq!(project.head(), receipt.new_revision);
}

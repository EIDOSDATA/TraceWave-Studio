//! @brief 목표 제약의 사유가 현재 영수증과 ZIP 복원 이력 양쪽에서 같은 목표에 표시되는지 확인한다.

mod recorded;

use super::editor;
use crate::Project;
use serde_json::{Value, json};
use uuid::Uuid;

/// @brief 일치하지 않는 대상이나 변경 근거가 없는 명령에서는 사유를 만들어 내지 않는다.
#[test]
fn archived_constraint_metadata_requires_the_same_target_and_section()
{
    let target = Uuid::new_v4().to_string();
    let mut command = json!({"design_rules_editor":{
        "selection":{"section":"parameter","target_id":target},
        "operation":"remove","reason":"이전 매개변수 제약 해제"
    }});
    let kind = "target.constraints.set";
    let metadata = editor(kind, &target, Some(&command), None).unwrap();
    assert_eq!(metadata["reason"], "이전 매개변수 제약 해제");
    assert_eq!(metadata["operation"], "remove");
    assert!(editor(kind, &Uuid::new_v4().to_string(), Some(&command), None).is_none());
    command["design_rules_editor"]["selection"]["section"] = json!("connection");
    assert!(editor(kind, &target, Some(&command), None).is_none());
    assert!(editor(kind, &target, Some(&json!({})), None).is_none());
}

/// @brief 목표 저장과 서로 다른 두 제약 편집의 명령, 사유, 개정 순서를 대조한다.
fn check_history(project: &Project, target: Uuid, revisions: [Uuid; 3])
{
    let desktop = project.desktop_target_evidence(project.saved_revision(), target).unwrap();
    let public = project.project_evidence(project.head(), Some(target)).unwrap();
    assert_eq!(desktop["history"], public["history"]);
    assert_eq!(desktop["history_context"], public["history_context"]);
    assert_eq!(desktop["history_total"], 3);
    for (index, reason) in ["매개변수 제작 범위", "기판 너비 한계", "대역 원문 채택"].into_iter().enumerate()
    {
        assert_eq!(desktop["history"][index][1], json!(revisions[index]));
        let context = &desktop["history_context"][index];
        assert_eq!(context["target_id"], json!(target));
        assert_eq!(context["operation"], "set");
        assert_eq!(context["reason"], reason);
    }
    assert_eq!(desktop["history"][0][2], "target.constraints.set");
    assert_eq!(desktop["history"][1][2], "target.constraints.set");
    assert_eq!(desktop["history"][2][2], "target.set");
}

/// @brief 저장 전 출처와 최신 적용 이력을 분리하고 재열기 및 보존 ZIP 복원 뒤 두 입력 사유를 유지한다.
#[test]
fn target_and_parameter_reasons_survive_reopen_and_archive_restore()
{
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("목표 변경 이력");
    let mut initial: Value = serde_json::from_slice(include_bytes!("../../../../tests/fixtures/initial.json")).unwrap();
    let parameter = Uuid::new_v4();
    initial["parameters"][parameter.to_string()] = json!({
        "id":parameter,"name":"선폭","quantity":{"value_si":9e-6,"dimension":"length",
            "display_unit":"um","status":"user_entered","source_refs":["제작 입력"]}
    });
    let mut project = Project::create(&path, &initial).unwrap();
    let created = project.create_desktop_target(project.head(), Uuid::new_v4(),
        Some("lorawan-eu868/0.1"), &json!({}), "대역 원문 채택").unwrap();
    let target = serde_json::from_value(created["target_id"].clone()).unwrap();
    let base = project.head();
    project.save(base).unwrap();
    let board = json!({"board_width_max.mode":"value","board_width_max.value":"61",
        "board_height_max.mode":"missing","board_thickness_max.mode":"missing"});
    let first = project.apply_desktop_target_constraints(base, target, Uuid::new_v4(), &board, "기판 너비 한계").unwrap();
    project.save(first.new_revision).unwrap();
    let bounds = json!({"minimum.mode":"value","minimum.value":"8","maximum.mode":"value","maximum.value":"10"});
    let second = project.apply_desktop_parameter_constraint(first.new_revision, target, parameter, Uuid::new_v4(),
        &bounds, "매개변수 제작 범위").unwrap();
    let pending = project.desktop_target_evidence(first.new_revision, target).unwrap();
    assert_eq!(pending["saved_revision"], json!(first.new_revision));
    assert_eq!(pending["history_revision"], json!(second.new_revision));
    let revisions = [second.new_revision, first.new_revision, base];
    check_history(&project, target, revisions);
    project.save(second.new_revision).unwrap();
    drop(project);

    let reopened = Project::open(&path).unwrap();
    check_history(&reopened, target, revisions);
    let zip = folder.path().join("목표 이력.zip");
    let preview = crate::preview_project_archive(&reopened, true).unwrap();
    crate::build_project_archive(&reopened, true, preview["review_hash"].as_str().unwrap(), &zip).unwrap();
    let destination = folder.path().join("복원");
    let review = crate::review_archive_for_restore(&zip, &destination).unwrap();
    crate::restore_project_archive(&zip, &destination, review["review_hash"].as_str().unwrap()).unwrap();
    let restored = Project::open(&destination).unwrap();
    check_history(&restored, target, revisions);
    assert_eq!(restored.read_revision(base).unwrap(), reopened.read_revision(base).unwrap());
}

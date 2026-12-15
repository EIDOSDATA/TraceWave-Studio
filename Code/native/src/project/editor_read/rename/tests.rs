//! @brief 이름 변경의 생성 차단, 임시 표시, 동일 요청과 저장 개정 보존을 검증한다.

mod bindings;
mod fixtures;

use super::*;
use crate::HistoryRequest;
use fixtures::*;

/// @brief 실패한 이름 변경은 개정, 편집 영수증과 이력을 남기지 않아야 한다.
fn assert_unchanged(project: &Project, revision: Uuid, original: &Value)
{
    assert_eq!(project.head(), revision);
    assert_eq!(project.saved_revision(), revision);
    assert_eq!(project.revision_ids().count(), 1);
    assert_eq!(project.edit_receipts().count(), 0);
    assert_eq!(project.history_status().undo_count, 0);
    assert_eq!(project.history_status().redo_count, 0);
    assert_eq!(project.read_revision(revision).unwrap(), *original);
}

/// @brief 이름만 전달해도 새 네트를 만들 수 있는 공용 편집 경로와 이름 변경을 구분한다.
#[test]
fn rename_never_creates_objects()
{
    let root = tempfile::tempdir().unwrap();
    let document = initial();
    let mut project = Project::create(&root.path().join("생성 차단"), &document).unwrap();
    let head = project.head();
    for kind in ["new_net", "new_parameter", "new_material", "new_port", "hole", "unknown"]
    {
        assert!(project.desktop_rename_target(head, kind, Some(NET)).is_err());
        let error = project.apply_desktop_object_name(head, Uuid::new_v4(), kind, NET, "급전선").unwrap_err();
        assert!(matches!(error, Error::FieldContext { path: "selection", .. }));
    }
    assert_unchanged(&project, head, &document);
    let created = project.apply_desktop_properties(head, Uuid::new_v4(), b"test.new_net",
        &json!({"kind":"new_net","id":NET}), &json!({"name":"급전선"})).unwrap();
    let draft = project.read_revision(created.new_revision).unwrap();
    assert_eq!(draft["nets"], json!([{"id":NET,"name":"급전선"}]));
    assert_eq!(project.saved_revision(), head);
}

/// @brief 잘못된 이름과 중복, 변경 없음 및 종류가 다른 식별자를 모두 거절한다.
#[test]
fn invalid_or_ambiguous_names_leave_no_edits()
{
    let root = tempfile::tempdir().unwrap();
    let document = connected();
    let mut project = Project::create(&root.path().join("입력 검사"), &document).unwrap();
    let head = project.head();
    for name in [" 이름", "이름 ", "도체\n원문", "   ", "", &"선".repeat(257)]
    {
        let error = project.apply_desktop_object_name(head, Uuid::new_v4(), "geometry", TRACE, name).unwrap_err();
        assert!(error.to_string().starts_with("E_SCHEMA "));
    }
    for name in ["기준선", "선 01"]
    {
        let error = project.apply_desktop_object_name(head, Uuid::new_v4(), "geometry", TRACE, name).unwrap_err();
        assert!(error.to_string().starts_with("E_CONFLICT "));
    }
    for id in [BOARD, Uuid::new_v4()]
    {
        assert!(project.desktop_rename_target(head, "geometry", Some(id)).is_err());
        assert!(project.apply_desktop_object_name(head, Uuid::new_v4(), "geometry", id, "검토선").is_err());
    }
    assert_unchanged(&project, head, &document);
    let longest = "선".repeat(256);
    let changed = project.apply_desktop_object_name(head, Uuid::new_v4(), "geometry", TRACE, &longest).unwrap();
    assert_eq!(project.read_revision(changed.new_revision).unwrap()["geometry"][0]["name"], longest);
}

/// @brief 임시 이름과 다른 종류의 실제 이름은 사용할 수 있고 같은 종류의 저장 이름은 거절한다.
#[test]
fn first_conductor_name_uses_only_stored_peers()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("첫 도체 이름");
    let mut document = connected();
    document["geometry"][0].as_object_mut().unwrap().remove("name");
    let mut project = Project::create(&path, &document).unwrap();
    let head = project.head();
    let (target, check) = project.desktop_rename_input(head, "geometry", Some(TRACE)).unwrap();
    assert_eq!(target, project.desktop_rename_target(head, "geometry", Some(TRACE)).unwrap());
    assert_eq!(target["name_state"], "temporary");
    assert_eq!(target["label"], "선 01");
    for name in ["선 01", "신호", &"층".repeat(256)]
    {
        assert!(check.issue(name).is_none());
    }
    for (name, detail) in [("기준선", "이미 있는"), (" 선", "공백"), ("선 ", "공백"), ("", "입력"),
        ("선\n끝", "제어 문자"), ("   ", "입력"), ("선\0끝", "제어 문자"), (&"층".repeat(257), "256자")]
    {
        assert!(check.issue(name).unwrap().contains(detail));
        assert!(project.apply_desktop_object_name(head, Uuid::new_v4(), "geometry", TRACE, name).is_err());
    }
    let (_, other) = project.desktop_rename_input(head, "geometry", Some(RETURN)).unwrap();
    assert!(other.issue("선 01").is_none());
    assert!(other.issue("기준선").unwrap().contains("현재 이름"));
    assert_unchanged(&project, head, &document);

    let command = Uuid::new_v4();
    let receipt = project.apply_desktop_object_name(head, command, "geometry", TRACE, "선 01").unwrap();
    project.save(receipt.new_revision).unwrap();
    drop(project);
    let mut project = Project::open(&path).unwrap();
    assert_eq!(project.apply_desktop_object_name(head, command, "geometry", TRACE, "선 01").unwrap(), receipt);
    assert!(project.desktop_rename_input(head, "geometry", Some(TRACE)).is_err());
    let (stored, current) = project.desktop_rename_input(receipt.new_revision, "geometry", Some(TRACE)).unwrap();
    assert_eq!(stored["name_state"], "stored");
    assert_eq!(stored["name"], target["label"]);
    assert!(current.issue("선 01").unwrap().contains("현재 이름"));
    assert_eq!(project.edit_receipts().count(), 1);
    assert_eq!(project.read_revision(head).unwrap(), document);
    let undo = project.undo(&history(receipt.new_revision)).unwrap();
    assert_eq!(project.read_revision(undo.new_revision).unwrap()["geometry"], document["geometry"]);
    let redo = project.redo(&history(undo.new_revision)).unwrap();
    assert_eq!(project.read_revision(redo.new_revision).unwrap()["geometry"][0]["name"], "선 01");
}

/// @brief 이력 명령마다 기준 개정을 지정하고 새로운 요청 키와 명령을 발급한다.
fn history(expected_revision: Uuid) -> HistoryRequest
{
    HistoryRequest
    {
        request_key: Uuid::new_v4(),
        command_id: Uuid::new_v4(),
        expected_revision,
    }
}

/// @brief 임시 표시를 원본에 쓰지 않고 편집, 재전송, 되돌리기와 다시 실행을 구별한다.
#[test]
fn unnamed_board_reopens_replays_and_restores_absent_name()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("기판 이름");
    let mut document = initial();
    document["board"].as_object_mut().unwrap().remove("name");
    let mut project = Project::create(&path, &document).unwrap();
    let head = project.head();
    let temporary = project.desktop_rename_target(head, "board", None).unwrap();
    assert_eq!(temporary, json!({"kind":"board","id":BOARD,"name":null,"label":"기판 01","name_state":"temporary"}));
    assert_unchanged(&project, head, &document);

    let command = Uuid::new_v4();
    let receipt = project.apply_desktop_object_name(head, command, "board", BOARD, "시험 기판").unwrap();
    assert_eq!(project.saved_revision(), head);
    assert!(project.desktop_rename_items(head).is_err());
    project.save(receipt.new_revision).unwrap();
    drop(project);

    let mut project = Project::open(&path).unwrap();
    assert_eq!(project.apply_desktop_object_name(head, command, "board", BOARD, "시험 기판").unwrap(), receipt);
    let conflict = project.apply_desktop_object_name(head, command, "board", BOARD, "다른 기판").unwrap_err();
    assert!(matches!(conflict, Error::IdempotencyConflict(_)));
    assert!(project.apply_desktop_object_name(head, Uuid::new_v4(), "board", BOARD, "다른 기판").is_err());
    assert_eq!(project.head(), receipt.new_revision);
    assert_eq!(project.revision_ids().count(), 2);
    assert_eq!(project.edit_receipts().count(), 1);
    assert_eq!(project.history_status().undo_count, 1);
    let undo = project.undo(&history(receipt.new_revision)).unwrap();
    assert_eq!(project.desktop_rename_target(undo.new_revision, "board", Some(BOARD)).unwrap(), temporary);
    assert_eq!(project.read_revision(undo.new_revision).unwrap()["board"], document["board"]);
    let redo = project.redo(&history(undo.new_revision)).unwrap();
    assert_eq!(project.read_revision(redo.new_revision).unwrap()["board"]["name"], "시험 기판");
    assert_eq!(project.read_revision(head).unwrap(), document);
    assert_eq!(project.saved_revision(), receipt.new_revision);
}

/// @brief 여덟 종류의 이름 외에 원본 출처와 폭 결합, 재료·단자 참조, 과거 결과가 바뀌지 않는다.
#[test]
fn all_kinds_preserve_references_and_public_editor_names()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("객체 이름");
    let original = connected();
    let mut project = Project::create(&path, &original).unwrap();
    let first = project.head();
    let mut expected = original.clone();
    let parameter = format!("/parameters/{PARAMETER}/name");
    let targets = [
        ("project", project.id(), "/metadata/name", "급전 설계"),
        ("board", BOARD, "/board/name", "기판 원본"),
        ("parameter", PARAMETER, parameter.as_str(), "급전 폭"),
        ("material", MATERIAL, "/materials/0/name", "도체 재료"),
        ("layer", LAYER, "/stackup/0/name", "상부 신호층"),
        ("net", NET, "/nets/0/name", "입력 네트"),
        ("geometry", TRACE, "/geometry/0/name", "입력 도체"),
        ("port", PORT, "/ports/0/name", "입력 급전"),
    ];
    let items = project.desktop_rename_items(first).unwrap();
    assert_eq!(items.len(), targets.len() + 1);
    for (kind, id, path, name) in targets
    {
        let before = project.head();
        let item = project.desktop_rename_target(before, kind, Some(id)).unwrap();
        assert!(items.contains(&item));
        let receipt = project.apply_desktop_object_name(before, Uuid::new_v4(), kind, id, name).unwrap();
        let after = receipt.new_revision;
        let current = project.read_revision(after).unwrap();
        *expected.pointer_mut(path).unwrap() = json!(name);
        expected["revision_id"] = json!(after);
        expected["parent_revision_ids"] = json!([before]);
        expected["metadata"]["modified_at"] = current["metadata"]["modified_at"].clone();
        assert_eq!(current, expected, "{kind}");
        let selected = project.desktop_rename_target(after, kind, Some(id)).unwrap();
        assert_eq!(selected, json!({"kind":kind,"id":id,"name":name,"label":name,"name_state":"stored"}));
        let editor = project.public_editor(after, &json!({"kind":kind,"id":id}), false, None).unwrap();
        let fields = editor["selection"]["fields"].as_array().unwrap();
        assert!(fields.iter().any(|field| field["key"] == "name" && field["value"] == name && field["readonly"] == false));
        assert_eq!(project.saved_revision(), first);
    }
    let last = project.head();
    project.save(last).unwrap();
    drop(project);
    let reopened = Project::open(&path).unwrap();
    assert_eq!(reopened.saved_revision(), last);
    assert_eq!(reopened.history_status().undo_count, targets.len());
    assert_eq!(reopened.read_revision(last).unwrap(), expected);
    assert_eq!(reopened.read_revision(first).unwrap(), original);
}

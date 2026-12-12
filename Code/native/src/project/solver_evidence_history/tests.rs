//! @brief 도체 이력의 대상 개정과 편집 영수증을 대조한다.

use super::*;
use crate::{HistoryRequest, MoveRequest};
use std::fs;
use std::path::Path;

mod recorded;

/// @brief 원 명령을 저장하지 않던 취소 목록에서 1 mm 이동, 취소와 다시 실행을 만든다.
fn legacy_move(path: &Path) -> (Project, MoveRequest, HistoryRequest, HistoryRequest)
{
    let document = serde_json::from_slice(include_bytes!("../../../tests/fixtures/initial.json")).unwrap();
    let mut project = Project::create(path, &document).unwrap();
    let movement = MoveRequest
    {
        request_key: Uuid::new_v4(),
        command_id: Uuid::new_v4(),
        expected_revision: project.head(),
        geometry_id: Uuid::from_u128(3),
        dx_mm: 1.0,
        dy_mm: 0.0,
    };
    let moved = project.move_conductor(&movement).unwrap();
    project.state.history.as_mut().unwrap().undo.back_mut().unwrap().command_id = None;
    let undo = HistoryRequest
    {
        request_key: Uuid::new_v4(),
        command_id: Uuid::new_v4(),
        expected_revision: moved.new_revision,
    };
    let undone = project.undo(&undo).unwrap();
    let redo = HistoryRequest
    {
        request_key: Uuid::new_v4(),
        command_id: Uuid::new_v4(),
        expected_revision: undone.new_revision,
    };
    project.redo(&redo).unwrap();
    (project, movement, undo, redo)
}

/// @brief 불완전한 구형 영수증은 실제 대상 개정으로 복원하며 재조회로 저장본을 바꾸지 않는다.
#[test]
fn missing_target_command_uses_revision_across_save_and_reopen()
{
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("대상 개정만 남은 도체");
    let (mut project, movement, undo, redo) = legacy_move(&path);
    let revision = project.head();
    project.save(revision).unwrap();
    drop(project);
    let state = fs::read(path.join("state.json")).unwrap();
    let mut project = Project::open(&path).unwrap();
    let page = project.desktop_geometry_history(revision, movement.geometry_id, 0).unwrap();
    assert_eq!(page["rows"].as_array().unwrap().len(), 3);
    for (index, request, direction) in [(0, &redo, "redo"), (1, &undo, "undo")]
    {
        let row = &page["rows"][index];
        assert_eq!(row["command_id"], json!(request.command_id));
        assert_eq!(row["parent_revision_id"], json!(request.expected_revision));
        assert_eq!(row["command_type"], "geometry.set");
        assert_eq!(row["history_action"]["direction"], direction);
        assert_eq!(row["history_action"]["target_command_id"], json!(movement.command_id));
        assert_eq!(row["fields"], json!(["end", "start"]));
    }
    assert_eq!(page["rows"][0]["before"], page["rows"][1]["after"]);
    assert_eq!(page["rows"][0]["after"], page["rows"][2]["after"]);
    assert_eq!(project.redo(&redo).unwrap().new_revision, revision);
    assert_eq!(fs::read(path.join("state.json")).unwrap(), state);
}

/// @brief 대상 개정과 다른 명령을 연결하거나 원본 명령 ID가 중복되면 잘못된 종류를 표시하지 않는다.
#[test]
fn contradictory_target_or_duplicate_command_is_rejected()
{
    let folder = tempfile::tempdir().unwrap();
    let (mut project, movement, undo, redo) = legacy_move(&folder.path().join("잘못된 명령 연결"));
    let revision = project.head();
    let action = project.state.receipts.get_mut(&redo.request_key).unwrap().history_action.as_mut().unwrap();
    action.target_command = Some(undo.command_id);
    assert!(matches!(project.desktop_geometry_history(revision, movement.geometry_id, 0), Err(Error::Integrity(_))));
    let record = project.state.receipts.get_mut(&redo.request_key).unwrap();
    record.history_action.as_mut().unwrap().target_command = None;
    record.command_id = movement.command_id;
    assert!(matches!(project.desktop_geometry_history(revision, movement.geometry_id, 0), Err(Error::Integrity(_))));
}

/// @brief 보존 명령의 정방향과 역방향 종류가 서로 다를 때도 실제 방향과 대상 ID를 복원한다.
#[test]
fn archived_target_preserves_forward_and_inverse_kinds()
{
    let folder = tempfile::tempdir().unwrap();
    let (project, movement, undo, redo) = legacy_move(&folder.path().join("보존 명령 연결"));
    let original = json!({"command":{"type":"geometry.set"}, "inverse_command":{"type":"geometry.remove"}});
    let link = CommandLink::Original {id:movement.command_id, record:&original};
    let index = BTreeMap::from([(undo.expected_revision, link)]);
    for (request, expected) in [(undo, "geometry.remove"), (redo, "geometry.set")]
    {
        let link = CommandLink::Live(&project.state.receipts[&request.request_key]);
        let (_, kind, history) = command::fields(Some(&link), &index).unwrap();
        assert_eq!(kind, expected);
        assert_eq!(history["target_command_id"], json!(movement.command_id));
        let (_, unknown, history) = command::fields(Some(&link), &BTreeMap::new()).unwrap();
        assert!(unknown.is_null());
        assert!(history["target_command_id"].is_null());
    }
}

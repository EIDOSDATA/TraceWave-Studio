//! @brief 목표 변경을 다시 보내지 않고 원래 명령·요청 키·입력 개정·접수 개정의 관계를 확인한다.

use super::{DesktopEditAuthority, Error, Result, STATE_FILE, Uuid, Value, create_project, fs, json};
use crate::project::{external_key, target_editor::verified_receipt};
use crate::{HistoryRequest, canonical_hash};

/// @brief 공백을 포함한 키로 추가한 목표가 나중에 바뀌거나 삭제돼도 당시 이름과 개정을 읽는다.
#[test]
fn historical_target_is_identified_across_delete_undo_and_redo() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("목표 추가와 삭제");
    let mut project = create_project(&path)?;
    let source = project.desktop_request_source();
    let add = Uuid::new_v4();
    let edit = Uuid::new_v4();
    let remove = Uuid::new_v4();
    let epoch = project.issue_epoch(100)?.id;
    let key = " 원래 주파수 목표 ";
    let input = json!({
        "expected_revision": project.head(), "target_id": null, "command_id": add, "operation": "set",
        "preset_id": "lorawan-eu868/0.1", "values": {"name": "입력 이름"}, "reason": "목표 추가"
    });
    let digest = canonical_hash(&input)?;
    let created = project.public_target_editor_apply(epoch, key, digest.clone(), &input, 101)?;
    let id = serde_json::from_value(created["target_id"].clone())?;
    let applied = project.head();
    project.save(applied)?;
    project.apply_desktop_target_edit(applied, id, edit, &json!({"name": "새 이름"}), "이름 변경")?;
    project.remove_desktop_target(project.head(), id, remove, "검수 후 삭제")?;
    let request = |expected_revision| HistoryRequest
    {
        expected_revision, request_key: Uuid::new_v4(), command_id: Uuid::new_v4(),
    };
    let undo = request(project.head());
    project.undo(&undo)?;
    let redo = request(project.head());
    project.redo(&redo)?;
    let head = project.head();
    let file = path.join(STATE_FILE);
    let bytes = fs::read(&file)?;
    assert_eq!(project.public_target_editor_apply(epoch, key, digest, &input, 102)?, created);
    assert_eq!(project.head(), head);
    drop(project);
    let first = source.lookup_request_key(epoch, key)?;
    assert_eq!(first, source.lookup_request_id(add)?);
    assert_eq!(first["saved"], json!(applied));
    assert_eq!(first["head"], json!(head));
    assert_eq!(first["receipt"]["revision"], json!(applied));
    assert_eq!(first["receipt"]["target"], json!({"id":id, "action":"create", "before":null, "after":"입력 이름"}));
    assert!(source.lookup_request_key(epoch, key.trim())?["receipt"].is_null());
    assert!(!first.to_string().contains(key));
    for (command, expected) in [
        (edit, json!({"id":id, "action":"update", "before":"입력 이름", "after":"새 이름"})),
        (remove, json!({"id":id, "action":"remove", "before":"새 이름", "after":null})),
    ]
    {
        let detail = source.lookup_request_id(command)?;
        assert_eq!(detail["receipt"]["target"], expected);
        assert_eq!(DesktopEditAuthority::read(&path, command)?.receipt.unwrap().changes, 1);
    }
    for command in [undo.command_id, redo.command_id]
    {
        let detail = source.lookup_request_id(command)?;
        assert_eq!(detail["receipt"]["kind"], "edit");
        assert!(detail["receipt"].get("target").is_none());
    }
    assert_eq!(fs::read(file)?, bytes);
    Ok(())
}

/// @brief 현재와 저장 개정 해시가 정상이더라도 불일치한 접수 자료는 세 조회 경로 모두에서 거절한다.
#[test]
fn target_corruption_is_rejected_by_command_original_key_and_direct_read() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("보존한 목표의 확인");
    let mut project = create_project(&path)?;
    let source = project.desktop_request_source();
    let epoch = project.issue_epoch(100)?.id;
    let command = Uuid::new_v4();
    let key = "원문 확인";
    let input = json!({
        "expected_revision": project.head(), "target_id": null, "command_id": command, "operation": "set",
        "preset_id": "lorawan-eu868/0.1", "values": {}, "reason": "주파수 조건"
    });
    let created = project.public_target_editor_apply(epoch, key, canonical_hash(&input)?, &input, 101)?;
    project.save(project.head())?;
    drop(project);
    let file = path.join(STATE_FILE);
    let raw = fs::read(&file)?;
    let state: Value = serde_json::from_slice(&raw)?;
    let index = external_key(epoch, key)?.to_string();
    let other = Uuid::new_v4();
    let id = &created["target_id"];
    let report = source.lookup_request_id(command)?;
    assert_eq!(report["receipt"]["target"]["id"], *id);
    for (field, invalid) in [
        ("/receipt/changed_ids", json!([])),
        ("/receipt/changed_ids", json!([other])),
        ("/receipt/changed_ids", json!([id, id])),
        ("/native_command/target_editor/metadata/target_id", json!(other)),
        ("/native_command/target_editor/metadata/operation", json!("remove")),
        ("/native_command/target_editor/metadata/profile", json!("다른 계약")),
        ("/native_command/target_editor/forward/payload/target/name", json!("다른 목표")),
        ("/native_command/target_editor/inverse/payload/id", json!(other)),
        ("/native_command/target_editor/inverse/type", json!("target.set")),
    ]
    {
        let mut copy = state.clone();
        *copy["receipts"][&index].pointer_mut(field).unwrap() = invalid;
        let changed = serde_json::to_vec(&copy)?;
        fs::write(&file, &changed)?;
        assert!(matches!(source.lookup_request_id(command), Err(Error::Integrity(_))), "{field}");
        assert!(matches!(source.lookup_request_key(epoch, key), Err(Error::Integrity(_))), "{field}");
        assert!(matches!(DesktopEditAuthority::read(&path, command), Err(Error::Integrity(_))), "{field}");
        assert_eq!(fs::read(&file)?, changed);
        fs::write(&file, &raw)?;
        assert_eq!(source.lookup_request_key(epoch, key)?, report);
    }
    assert_eq!(fs::read(file)?, raw);
    Ok(())
}

/// @brief 이전 개정의 배열 정렬과 매개변수 수량을 그대로 두고 일반 설계 명령에는 편집기 전용 정보를 요구하지 않는다.
#[test]
fn removing_a_historical_target_preserves_previous_references_and_order() -> Result<()>
{
    let id = Uuid::from_u128(3);
    let other = json!({"id": Uuid::from_u128(1), "name": "동일한 이름"});
    let last = json!({"id": Uuid::from_u128(2), "name": "다른 목표"});
    let original = json!({
        "id": id, "name": "동일한 이름", "band": {"start":{"parameter_id":Uuid::from_u128(4)}}
    });
    let mut row = original.clone();
    row["revision_id"] = json!(Uuid::new_v4());
    let before = json!({"targets":[row, last, other]});
    let after = json!({"targets":[other, last]});
    let forward = json!({"type":"target.remove", "payload":{"id":id}});
    let inverse = json!({"type":"target.set", "payload":{"target":original}});
    let read = |document: &Value| verified_receipt(&before, document, &forward, &inverse, None, &[id]);
    let info = read(&after)?;
    assert_eq!(info["action"], "remove");
    assert_eq!(info["id"], json!(id));
    assert_eq!(info["before"], "동일한 이름");
    assert!(read(&json!({"targets":[other, other, last]})).is_err());
    assert!(read(&json!({"targets":[last]})).is_err());
    assert!(read(&before).is_err());
    let mut altered = inverse.clone();
    altered["payload"]["target"]["band"]["start"]["parameter_id"] = json!(Uuid::new_v4());
    assert!(verified_receipt(&before, &after, &forward, &altered, None, &[id]).is_err());
    Ok(())
}

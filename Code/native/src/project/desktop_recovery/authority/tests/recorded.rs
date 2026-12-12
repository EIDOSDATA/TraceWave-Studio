//! @brief 436의 G001 응답 유실 사본에서 당시 신청과 인스턴스 및 검토 해시를 대조한다.

use super::*;
use crate::DesktopRecoveryPreview;
use crate::canonical::sha256;
use crate::project::recorded_fixture::open_copy;
use crate::project::{PublicEdit, PublicRequest};
use std::path::PathBuf;

const ENVIRONMENT: &str = "TRACEWAVE_UI01_UNKNOWN";
const STATE_HASH: &str = "9583650b6927f37ad9ffd2ede2a7781904912475d8b0e9369b541159bb2152c2";
const COMMAND: &str = "3a1dfd6e-289d-4b33-b2f5-a7713a425f11";

/// @brief 응답이 유실된 최초 접수의 보존 기간 안팎을 재현하고 복구 사본에 한 번만 반영됐는지 확인한다.
#[test]
#[ignore = "TRACEWAVE_UI01_UNKNOWN에 436의 G001 응답 유실 승인 사본과 보낸 요청이 필요합니다."]
fn recorded_g001_receipt_survives_replay_expiry_and_recovery() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let mut project = open_copy(ENVIRONMENT, folder.path(), "Rust", STATE_HASH);
    let original = PathBuf::from(std::env::var_os(ENVIRONMENT).unwrap());
    let raw = fs::read(original.join("보낸 요청.json"))?;
    assert_eq!(sha256(&raw), "44a793e2969f637e4ed4a1fc012fc89e290e45af8ce134799a5574fe9c06b95c");
    let frame: Value = serde_json::from_slice(&raw)?;
    let params = &frame["params"];
    let input = &params["input"];
    let command = Uuid::parse_str(COMMAND).unwrap();
    let expected = Uuid::parse_str("98987052-7fc0-49ba-b5d6-3273270607e7").unwrap();
    let applied = Uuid::parse_str("d87ef631-68e7-437f-9a24-b6728d540d17").unwrap();
    let instance = Uuid::parse_str("0a0c40f8-3bdb-4591-89c4-89595907763c").unwrap();
    let path = project.root.clone();
    let authority = DesktopEditAuthority::read(&path, command)?;
    assert_eq!((authority.saved, authority.head), (expected, applied));
    let receipt = authority.receipt.unwrap();
    assert_eq!(receipt.parents, [expected]);
    assert_eq!(receipt.revision, applied);
    assert_eq!(receipt.template_instance, Some(instance));
    assert_eq!(receipt.changes, 9);
    assert_eq!(receipt.revision_hash, "2fcefd73a54fbe6bf3c0d639bde8329db5bb647151964174c346705a129c88af");
    assert_eq!(receipt.file_hash, "be1e2fe811c62aa088db05fd8e1195468663f070d90ef714d078e7abbdfe6fc9");
    let request = || -> Result<PublicRequest>
    {
        Ok(PublicRequest
        {
            epoch: serde_json::from_value(params["request_key_epoch"].clone())?,
            key: params["request_key"].as_str().unwrap().to_owned(),
            digest: canonical_hash(&json!({"method":frame["method"], "context":params["context"], "input":input}))?,
            command: serde_json::from_value(input["command_id"].clone())?,
            expected: serde_json::from_value(input["expected_revision"].clone())?,
            edit: PublicEdit::TemplateApply { input: input.clone() },
        })
    };
    let (replay, _) = project.public_edit(request()?, 1_797_182_304)?;
    assert_eq!(replay.new_revision, receipt.revision);
    assert_eq!(replay.revision_hash, receipt.revision_hash);
    assert!(matches!(project.public_edit(request()?, 1_797_182_305), Err(Error::IdempotencyExpired(_))));
    assert_eq!(project.revision_ids().count(), 2);
    let document = project.read_revision(applied)?;
    assert_eq!(document["extensions"]["rfad.template-origin"]["instances"].as_array().unwrap().len(), 1);
    drop(project);

    let destination = folder.path().join("복구 위치");
    fs::create_dir(&destination)?;
    let restored = DesktopRecoveryPreview::read(&path)?.publish_candidate(&path, &destination)?;
    let recovered = DesktopEditAuthority::read(&restored, command)?;
    assert_eq!((recovered.saved, recovered.head), (applied, applied));
    assert_eq!(recovered.receipt.unwrap().parents, [expected]);
    assert_eq!(Project::open(&restored)?.read_revision(applied)?, document);
    assert_eq!(sha256(&fs::read(path.join(STATE_FILE))?), STATE_HASH);
    Ok(())
}

/// @brief 정규 개정 자체가 정상이어도 영수증의 출처나 생성 객체가 다르면 복구 확정을 보류한다.
#[test]
#[ignore = "TRACEWAVE_UI01_UNKNOWN에 436의 G001 응답 유실 승인 사본이 필요합니다."]
fn recorded_g001_rejects_swapped_instance_review_and_changed_objects() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let project = open_copy(ENVIRONMENT, folder.path(), "Rust", STATE_HASH);
    let path = project.root.clone();
    drop(project);
    let file = path.join(STATE_FILE);
    let command = Uuid::parse_str(COMMAND).unwrap();
    let state: Value = serde_json::from_slice(&fs::read(&file)?)?;
    for field in ["instance", "preview_hash", "changed_ids", "revision_hash"]
    {
        let mut damaged = state.clone();
        let entry = damaged["receipts"].as_object_mut().unwrap().values_mut().next().unwrap();
        match field
        {
            "instance" => entry["native_command"]["template"][field] = json!(Uuid::new_v4()),
            "preview_hash" => entry["native_command"]["template"][field] = json!("0".repeat(64)),
            "changed_ids" => entry["receipt"][field][0] = json!(Uuid::new_v4()),
            "revision_hash" => entry["receipt"][field] = json!("0".repeat(64)),
            _ => unreachable!(),
        }
        let bytes = canonical_bytes(&damaged)?;
        fs::write(&file, &bytes)?;
        assert!(matches!(DesktopEditAuthority::read(&path, command), Err(Error::Integrity(_))), "{field}");
        assert_eq!(fs::read(&file)?, bytes);
    }
    Ok(())
}

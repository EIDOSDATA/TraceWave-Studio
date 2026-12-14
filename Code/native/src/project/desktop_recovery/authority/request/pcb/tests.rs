//! @brief 실제 전송으로 만든 독립 사본에서 과거 응답과 현재 접수량을 따로 대조한다.

use crate::canonical::sha256;
use crate::project::{PcbTransfer, RETENTION_SECONDS, STATE_FILE, external_key};
use crate::{Error, Project, Result, canonical_hash};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{fs, path::Path};
use uuid::Uuid;

mod damaged;
mod recorded;

const BEGIN: &str = "  원문 등록  ";
const FIRST: &str = "  첫 조각  ";
const NAME: &str = "상면 동박.gbr";
const OTHER: &str = "하면 동박.gbr";
const RAW: &[u8] = b"G04 TOP*\r\nM02*";
const BOTTOM: &[u8] = b"M02*";

/// @brief 공개 전송 요청의 해시에는 프로젝트와 동작을 모두 포함한다.
fn digest(project: &Project, method: &str, input: &Value) -> Result<String>
{
    canonical_hash(&json!({"method":method, "context":{"project_id":project.id()}, "input":input}))
}

/// @brief 두 원문을 선언하고 첫 파일의 중간까지만 접수한다.
fn partial(path: &Path) -> Result<(Project, Uuid, Uuid)>
{
    let initial = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/initial.json"));
    let mut project = Project::create(path, &serde_json::from_slice(initial)?)?;
    let epoch = project.issue_epoch(100)?.id;
    let input = json!({"format":"gerber_x2", "files":[
        {"path":NAME, "bytes":RAW.len(), "sha256":sha256(RAW)},
        {"path":OTHER, "bytes":BOTTOM.len(), "sha256":sha256(BOTTOM)},
    ]});
    let hash = digest(&project, "pcb.import.begin", &input)?;
    let begin = PcbTransfer::Begin {input:&input, workspace_full:false};
    let response = project.pcb_import_transfer(epoch, BEGIN, hash, begin, 101)?;
    let id = serde_json::from_value(response["upload_id"].clone())?;
    chunk(&mut project, epoch, id, FIRST, NAME, 0, &RAW[..4])?;
    Ok((project, epoch, id))
}

/// @brief 파일별로 다른 시작 위치와 키를 사용해 공개 입력과 같은 바이트를 전송한다.
fn chunk(project: &mut Project, epoch: Uuid, id: Uuid, key: &str, path: &str, offset: usize, raw: &[u8]) -> Result<Value>
{
    let input = json!({"upload_id":id, "path":path, "offset":offset, "content_base64":STANDARD.encode(raw)});
    let hash = digest(project, "pcb.import.chunk", &input)?;
    let part = PcbTransfer::Chunk {
        upload:id, path:&input["path"], offset:&input["offset"], content:&input["content_base64"],
    };
    project.pcb_import_transfer(epoch, key, hash, part, 102)
}

/// @brief 전체 바이트를 받은 뒤에도 분석은 별도로 접수하고 원문만으로 적용 개정을 만들지 않는다.
#[test]
fn complete_transfer_and_parse_are_distinct_receipts() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let path = root.path().join("원문 접수");
    let (mut project, epoch, id) = partial(&path)?;
    let reader = project.desktop_request_source();
    let registered = reader.lookup_request_id(id)?;
    assert_eq!(registered, reader.lookup_request_key(epoch, BEGIN)?);
    assert_eq!(registered["receipt"]["kind"], "pcb");
    assert_eq!(registered["receipt"]["action"], "begin");
    assert_eq!(registered["receipt"]["state"], "uploading");
    assert_eq!(registered["receipt"]["received"], 4);
    assert_eq!(registered["receipt"]["complete"], false);
    assert!(registered["receipt"]["input"].is_null());
    assert!(reader.lookup_request_key(epoch, FIRST.trim())?["receipt"].is_null());
    assert!(reader.lookup_request_key(Uuid::new_v4(), FIRST)?["receipt"].is_null());
    let bottom = chunk(&mut project, epoch, id, "하면", OTHER, 0, BOTTOM)?;
    let report = reader.lookup_request_key(epoch, "하면")?;
    assert_eq!(report["receipt"]["response"], bottom);
    assert_eq!(report["receipt"]["response"]["complete"], true);
    assert_eq!(report["receipt"]["complete"], false);
    assert_eq!(report["receipt"]["received"], 4 + BOTTOM.len());
    assert!(chunk(&mut project, epoch, id, "잘못된 위치", NAME, 5, &RAW[4..]).is_err());
    chunk(&mut project, epoch, id, "상면 끝", NAME, 4, &RAW[4..])?;
    let report = reader.lookup_request_key(epoch, FIRST)?;
    let receipt = &report["receipt"];
    assert_eq!(receipt["action"], "chunk");
    assert_eq!(receipt["response"]["received"], 4);
    assert_eq!(receipt["response"]["complete"], false);
    assert_eq!(receipt["received"], RAW.len() + BOTTOM.len());
    assert_eq!(receipt["bytes"], receipt["received"]);
    assert_eq!(receipt["complete"], true);
    assert_eq!(receipt["state"], "uploading");
    assert_eq!(receipt["chunks"], 3);
    assert_eq!(receipt["receipts"], 4);
    assert_eq!(receipt["files"][0]["sha256"], sha256(RAW));
    assert_eq!(receipt["files"][0]["chunks"], 2);
    assert!(receipt["parse_job_id"].is_null());
    assert!(receipt["applied_revision"].is_null());
    let hash = digest(&project, "pcb.import.parse", &json!({"upload_id":id}))?;
    project.admit_pcb_import_parse(epoch, "분석", hash, id, 103)?;
    let file = path.join(STATE_FILE);
    let before = fs::read(&file)?;
    let sealed = reader.lookup_request_key(epoch, FIRST)?;
    let job = reader.lookup_request_key(epoch, "분석")?;
    assert_eq!(job["receipt"]["kind"], "job");
    assert_eq!(sealed["receipt"]["response"], receipt["response"]);
    assert_eq!(sealed["receipt"]["state"], "sealed");
    assert_eq!(sealed["receipt"]["input"], registered["head"]);
    assert_eq!(sealed["receipt"]["parse_job_id"], job["identity"]);
    assert_eq!(sealed["receipt"]["parse_state"], "queued");
    assert!(sealed["receipt"]["applied_revision"].is_null());
    assert_eq!(fs::read(file)?, before);
    Ok(())
}

/// @brief 폐기 후 재전송과 재열기는 이미 접수한 원문이나 개정을 추가하지 않는다.
#[test]
fn abandoning_partial_upload_keeps_the_first_chunk_and_replay() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let path = root.path().join("부분 폐기");
    let (mut project, epoch, id) = partial(&path)?;
    let hash = digest(&project, "pcb.import.abandon", &json!({"upload_id":id}))?;
    let abandoned = project.pcb_import_transfer(epoch, "폐기", hash, PcbTransfer::Abandon(id), 103)?;
    let file = path.join(STATE_FILE);
    let before = fs::read(&file)?;
    let reader = project.desktop_request_source();
    let report = reader.lookup_request_key(epoch, "폐기")?;
    assert_eq!(report["receipt"]["action"], "abandon");
    assert_eq!(report["receipt"]["response"], abandoned);
    assert_eq!(report["receipt"]["state"], "abandoned");
    assert_eq!(report["receipt"]["received"], 4);
    assert_eq!(report["receipt"]["receipts"], 3);
    assert_eq!(report["receipt"]["complete"], false);
    let replay = chunk(&mut project, epoch, id, FIRST, NAME, 0, &RAW[..4])?;
    assert_eq!(reader.lookup_request_key(epoch, FIRST)?["receipt"]["response"], replay);
    assert!(matches!(chunk(&mut project, epoch, id, FIRST, NAME, 0, BOTTOM), Err(Error::Conflict(_))));
    assert_eq!(project.pcb_import_receipt(external_key(epoch, FIRST)?, 102 + RETENTION_SECONDS)?["status"], "expired");
    assert_eq!(project.revision_ids().count(), 1);
    assert_eq!(fs::read(&file)?, before);
    drop(project);
    let reopened = Project::open(&path)?;
    assert_eq!(reopened.desktop_request_source().lookup_request_key(epoch, "폐기")?, report);
    assert_eq!(fs::read(file)?, before);
    Ok(())
}

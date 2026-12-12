//! @brief 원문 판독기의 검증을 보강해도 같은 요청의 작업 접수 영수증을 유지한다.

use super::mask;
use crate::canonical::sha256;
use crate::project::PcbTransfer;
use crate::{Error, Project, canonical_hash};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;
use std::fs;

/// @brief 원문을 봉인하고 다시 연 뒤 같은 요청에는 기존 작업만 반환하고 다른 요청은 충돌시킨다.
#[test]
fn replaying_a_sealed_gerber_request_keeps_the_first_job()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("거버 원문 보존");
    let initial = serde_json::from_slice(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/initial.json"))).unwrap();
    let mut project = Project::create(&path, &initial).unwrap();
    let now = 1_796_650_000;
    let epoch = project.issue_epoch(now).unwrap().id;
    let raw = mask("%TF.FilePolarity,Negative*%");
    let name = json!("mask.gbr");
    let input = json!({"format":"gerber_x2","files":[{"path":name,"bytes":raw.len(),"sha256":sha256(raw.as_bytes())}]});
    let begin = PcbTransfer::Begin { input: &input, workspace_full: false };
    let receipt = project.pcb_import_transfer(epoch, "begin", canonical_hash(&input).unwrap(), begin, now).unwrap();
    let upload = serde_json::from_value(receipt["upload_id"].clone()).unwrap();
    let content = json!(STANDARD.encode(raw.as_bytes()));
    let offset = json!(0);
    let chunk = PcbTransfer::Chunk { upload, path: &name, offset: &offset, content: &content };
    project.pcb_import_transfer(epoch, "chunk", canonical_hash(&content).unwrap(), chunk, now).unwrap();
    let digest = canonical_hash(&json!({"upload_id":upload})).unwrap();
    let first = project.admit_pcb_import_parse(epoch, "parse", digest.clone(), upload, now).unwrap();
    drop(project);

    let mut project = Project::open(&path).unwrap();
    let state = path.join("state.json");
    let before = fs::read(&state).unwrap();
    let replay = project.admit_pcb_import_parse(epoch, "parse", digest, upload, now + 1).unwrap();
    assert_eq!(first, replay);
    assert_eq!(project.state.jobs.len(), 1);
    let changed = project.admit_pcb_import_parse(epoch, "parse", sha256(b"changed"), upload, now + 1);
    assert!(matches!(changed, Err(Error::Conflict("같은 요청 키를 다른 명령에 사용할 수 없습니다."))));
    assert_eq!(fs::read(&state).unwrap(), before);
}

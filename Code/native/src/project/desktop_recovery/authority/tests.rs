//! @brief 편집이 게시된 뒤 응답 전달만 실패한 경우의 조회와 동일 요청 재전송을 확인한다.

use super::*;
use crate::{MoveRequest, Project, Session, Transport, canonical_bytes};
use serde_json::{Value, json};
use std::fs;
use std::io::{self, Cursor, Write};

mod recorded;
mod target;

/// @brief 응답을 기록하기 직전에 수신자가 연결을 닫는 경우를 재현한다.
struct ClosedReceiver;

impl Write for ClosedReceiver
{
    /// @brief 최초 출력부터 닫힌 파이프 오류를 반환한다.
    fn write(&mut self, _: &[u8]) -> io::Result<usize>
    {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    /// @brief 별도로 보관하는 출력 버퍼가 없다.
    fn flush(&mut self) -> io::Result<()>
    {
        Ok(())
    }
}

/// @brief 공용 도체 이동 비교의 최초 개정으로 독립 사본을 초기화한다.
fn create_project(path: &Path) -> Result<Project>
{
    let raw = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/initial.json"));
    Project::create(path, &serde_json::from_slice(raw)?)
}

/// @brief 1 mm 이동이 게시된 뒤 응답을 잃어도 조회와 저장 후 동일 재전송에서 개정이 늘지 않는다.
#[test]
fn broken_pipe_preserves_the_original_move_across_save_and_reopen() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("응답 유실과 한 번의 이동");
    let mut project = create_project(&path)?;
    let saved = project.saved_revision();
    let original = project.read_revision(saved)?;
    let command = Uuid::new_v4();
    let epoch = project.issue_epoch(time::OffsetDateTime::now_utc().unix_timestamp())?.id;
    let request = json!({
        "jsonrpc":"2.0", "method":"canvas.apply", "id":1,
        "params":{
            "contract_version":"rfad.api/2.0", "context":{"project_id":project.id()},
            "request_key_epoch":epoch, "request_key":"응답을 받지 못한 이동",
            "input":{"expected_revision":saved, "command_id":command, "operation":"translate",
                "values":{"id":Uuid::from_u128(3), "dx_mm":1, "dy_mm":0}}
        }
    });
    let mut message = canonical_bytes(&request)?;
    message.push(b'\n');
    let mut session = Session::new(project, Transport::JsonRpc);
    let error = session.serve(Cursor::new(message.clone()), ClosedReceiver).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    drop(session);

    let state = fs::read(path.join(STATE_FILE))?;
    let authority = DesktopEditAuthority::read(&path, command)?;
    let receipt = authority.receipt.unwrap();
    assert_eq!(authority.saved, saved);
    assert_ne!(authority.head, saved);
    assert_eq!(receipt.revision, authority.head);
    assert_eq!(receipt.parents, [saved]);
    assert_eq!(receipt.changes, 1);
    assert!(receipt.template_instance.is_none());
    let unknown = DesktopEditAuthority::read(&path, Uuid::new_v4())?;
    assert!(unknown.receipt.is_none());
    assert_eq!((unknown.head, unknown.saved), (authority.head, saved));
    assert_eq!(fs::read(path.join(STATE_FILE))?, state);
    let mut project = Project::open(&path)?;
    let moved = project.read_revision(receipt.revision)?;
    assert_eq!(canonical_hash(&moved)?, receipt.revision_hash);
    for end in ["start", "end"]
    {
        let old_x = original["geometry"][0][end][0]["value_si"].as_f64().unwrap();
        let new_x = moved["geometry"][0][end][0]["value_si"].as_f64().unwrap();
        assert!((new_x - old_x - 0.001).abs() < 1e-12);
        assert_eq!(moved["geometry"][0][end][1], original["geometry"][0][end][1]);
    }
    project.save(receipt.revision)?;
    drop(project);
    let state = fs::read(path.join(STATE_FILE))?;
    let mut output = Vec::new();
    let mut replay = Session::new(Project::open(&path)?, Transport::JsonRpc);
    assert!(replay.serve(Cursor::new(message), &mut output)?);
    drop(replay);
    let reply: Value = serde_json::from_slice(&output)?;
    assert_eq!(reply["result"]["new_revision"], json!(receipt.revision));
    assert_eq!(reply["result"]["revision_hash"], receipt.revision_hash);
    let reopened = Project::open(&path)?;
    assert_eq!(reopened.revision_ids().count(), 2);
    assert_eq!(reopened.head(), receipt.revision);
    assert_eq!(reopened.saved_revision(), receipt.revision);
    assert_eq!(reopened.read_revision(saved)?, original);
    assert_eq!(reopened.read_revision(receipt.revision)?, moved);
    assert_eq!(fs::read(path.join(STATE_FILE))?, state);
    Ok(())
}

/// @brief 현재·저장 개정과 분리된 과거 영수증도 실제 입력 개정이 손상되면 확인 완료로 표시하지 않는다.
#[test]
fn historical_receipt_requires_its_own_verified_parent_revision() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("중간 개정 대조");
    let mut project = create_project(&path)?;
    let saved = project.saved_revision();
    let mut moved = Vec::new();
    for _ in 0..3
    {
        let request = MoveRequest
        {
            request_key: Uuid::new_v4(), command_id: Uuid::new_v4(),
            expected_revision: project.head(), geometry_id: Uuid::from_u128(3),
            dx_mm: 1.0, dy_mm: 0.0,
        };
        let reply = project.move_conductor(&request)?;
        moved.push((request.command_id, reply.new_revision));
    }
    drop(project);
    let command = moved[1].0;
    let parent = moved[0].1;
    let state = fs::read(path.join(STATE_FILE))?;
    let result = DesktopEditAuthority::read(&path, command)?;
    assert_eq!((result.saved, result.head), (saved, moved[2].1));
    let receipt = result.receipt.unwrap();
    assert_eq!(receipt.parents, [parent]);
    assert_eq!(receipt.revision, moved[1].1);
    let file = path.join("revisions").join(parent.to_string()).join("project.json");
    let mut bytes = fs::read(&file)?;
    bytes[0] = b' ';
    fs::write(&file, bytes)?;
    assert!(matches!(DesktopEditAuthority::read(&path, command), Err(Error::Integrity(_))));
    assert!(DesktopEditAuthority::read(&path, moved[2].0)?.receipt.is_some());
    assert_eq!(fs::read(path.join(STATE_FILE))?, state);
    Ok(())
}

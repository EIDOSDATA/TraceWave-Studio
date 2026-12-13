//! @brief 조회 자체가 접수·재시작·상태 저장을 일으키지 않으며 원래 접수 키도 변경하지 않는지 확인한다.

use super::*;
use crate::Project;
use crate::canonical::sha256;
use crate::jobs::{JobRequest, Operation};
use crate::project::recorded_fixture::copy_project;
use std::{env, fs, path::PathBuf};

/// @brief 시험용 초기 문서 한 건을 비어 있는 임시 경로에 등록한다.
fn create(path: &Path) -> Result<Project>
{
    let raw = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/initial.json"));
    Project::create(path, &serde_json::from_slice(raw)?)
}

/// @brief 원본 기록자가 열린 동안 대기 작업을 조회해도 실행되지 않고 같은 키의 재접수는 원래 ID로 돌아간다.
#[test]
fn pending_job_lookup_does_not_resume_or_replace_the_request() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("대기 상태의 조회");
    let mut project = create(&path)?;
    let epoch = project.issue_epoch(100)?.id;
    let revision = project.head();
    let key = " 원래 키 ";
    let digest = "2".repeat(64);
    let request = || JobRequest
    {
        epoch, key: key.to_owned(), digest: digest.clone(), expected: Some(revision),
        operation: Operation::Open { summary: true },
    };
    let ack = project.admit_job(request(), 101)?;
    let id = serde_json::from_value(ack["job_id"].clone())?;
    let file = path.join(STATE_FILE);
    let before = fs::read(&file)?;
    let view = DesktopRecoveryPreview::read(&path)?;
    let report = view.lookup_request_key(&path, epoch, key)?;
    assert_eq!(report, view.lookup_request_id(&path, id)?);
    assert_eq!(report["receipt"]["input"], json!(revision));
    assert_eq!(report["receipt"]["state"], "queued");
    assert_eq!(report["receipt"]["events"], 1);
    assert!(!report.to_string().contains(key));
    assert!(view.lookup_request_key(&path, epoch, key.trim())?["receipt"].is_null());
    assert!(view.lookup_request_key(&path, Uuid::new_v4(), key)?["receipt"].is_null());
    assert!(view.lookup_request_id(&path, external_key(epoch, key)?)?["receipt"].is_null());
    assert!(view.lookup_request_key(&path, epoch, "").is_err());
    assert!(view.lookup_request_key(&path, epoch, &"가".repeat(129)).is_err());
    assert_eq!(project.admit_job(request(), 102)?, ack);
    assert!(matches!(project.replay_job(epoch, key, &"3".repeat(64), 103), Err(Error::Conflict(_))));
    assert_eq!(fs::read(file)?, before);
    Ok(())
}

/// @brief 시험에서 새로 만든 상태에만 오류를 넣어 다른 실행의 이벤트와 중복 ID를 거부하는지 본다.
#[test]
fn rejects_mixed_event_owners_and_duplicate_ids() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("중복 식별자 시험");
    let mut project = create(&path)?;
    let epoch = project.issue_epoch(100)?.id;
    let ack = project.admit_job(JobRequest
    {
        epoch, key: "조회".into(), digest: "4".repeat(64), expected: None,
        operation: Operation::Open { summary: true },
    }, 101)?;
    drop(project);
    let view = DesktopRecoveryPreview::read(&path)?;
    let id = serde_json::from_value(ack["job_id"].clone())?;
    let key = external_key(epoch, "조회")?.to_string();
    let file = path.join(STATE_FILE);
    let original: Value = serde_json::from_slice(&fs::read(&file)?)?;
    for duplicate in [false, true]
    {
        let mut data = original.clone();
        if duplicate
        {
            data["jobs"][Uuid::new_v4().to_string()] = original["jobs"][&key].clone();
        }
        else
        {
            data["jobs"][&key]["events"][0]["run_id"] = json!(Uuid::new_v4());
        }
        let bytes = serde_json::to_vec(&data)?;
        fs::write(&file, &bytes)?;
        assert!(matches!(view.lookup_request_id(&path, id), Err(Error::Integrity(_))));
        assert_eq!(fs::read(&file)?, bytes);
    }
    Ok(())
}

/// @brief 이미 보존한 실자료를 임시 위치로 복사한다. 작업자를 시작하거나 원래 폴더에 쓰지 않는다.
fn copy_case(root: &Path, source: &Path, sha: &str) -> Result<PathBuf>
{
    let path = root.join(source.file_name().unwrap());
    copy_project(source, &path);
    assert_eq!(sha256(&fs::read(path.join(STATE_FILE))?), sha);
    Ok(path)
}

/// @brief 실제 응답 유실의 요청 키, 중단된 작업, 같은 발행을 가리키는 두 영수증과 원래 ZIP을 대조한다.
#[test]
#[ignore = "TRACEWAVE_UI01_RECORDS에 G001 응답 유실과 작업·보고서 독립 검수 폴더가 필요합니다."]
fn recorded_lost_response_job_and_publications() -> Result<()>
{
    let root = PathBuf::from(env::var_os("TRACEWAVE_UI01_RECORDS").unwrap());
    let temp = tempfile::tempdir()?;
    let g001 = root.join("G001-Windows-응답유실-승인배치");
    let edit = copy_case(temp.path(), &g001.join("Rust"),
        "9583650b6927f37ad9ffd2ede2a7781904912475d8b0e9369b541159bb2152c2")?;
    let frame: Value = serde_json::from_slice(&fs::read(g001.join("보낸 요청.json"))?)?;
    let params = &frame["params"];
    let view = DesktopRecoveryPreview::read(&edit)?;
    let report = view.lookup_request_key(&edit, serde_json::from_value(params["request_key_epoch"].clone())?,
        params["request_key"].as_str().unwrap())?;
    assert_eq!(report["receipt"]["id"], params["input"]["command_id"]);
    assert_eq!(report["receipt"]["changes"], 9);
    let job = copy_case(temp.path(), &root.join("작업-Windows-로그진단-승인배치/강제 종료"),
        "051691d037db6df6a01cd20746ac976d467b993df25958030971a14735e57978")?;
    let id = Uuid::parse_str("a856454f-6d72-4cc0-a263-6b6bb5213cf0").unwrap();
    assert!(matches!(view.lookup_request_id(&job, id), Err(Error::Conflict(_))));
    let report = DesktopRecoveryPreview::read(&job)?.lookup_request_id(&job, id)?;
    assert_eq!(report["receipt"]["state"], "interrupted");
    assert_eq!(report["receipt"]["events"], 4);
    assert_eq!(report["receipt"]["pid"], 14748);
    let path = copy_case(temp.path(), &root.join("출력-Windows-보고서인계-승인배치/CAD 한글 교환 검증"),
        "21c36460552d5242adb582c1dbb36a8f3b828db05033d91c05b0007b98e7b487")?;
    let view = DesktopRecoveryPreview::read(&path)?;
    for id in ["777987e6-3da2-52aa-b0ff-e037cb1c23f1", "df82b76b-8148-58c4-927c-cdf0c876a1f0"]
    {
        let report = view.lookup_request_id(&path, Uuid::parse_str(id).unwrap())?;
        assert_eq!(report["receipt"]["receipts"], 2);
        let file = path.join("publications").join(format!("{id}.rfad.zip"));
        assert_eq!(report["receipt"]["sha256"], sha256(&fs::read(file)?));
    }
    Ok(())
}

//! @brief 보존 연구의 등록과 실행 당시 응답을 현재 상태와 분리하고 원본 보존을 검증한다.

use super::super::Query;
use crate::project::{STATE_FILE, StudyControl, external_key, recorded_fixture::open_copy};
use crate::{Error, Project, Result, canonical_hash};
use serde_json::{Value, json};
use std::{env, fs, path::PathBuf};
use uuid::Uuid;

mod damaged;

/// @brief 실제 보존한 응답을 찾아 키 원문을 재구성하지 않고 조회한다.
fn check_study(project: &Project, id: Uuid, kind: &str, controls: usize) -> Result<Value>
{
    let reader = project.desktop_request_source();
    let state_file = reader.path().join(STATE_FILE);
    let original = fs::read(&state_file)?;
    let state: Value = serde_json::from_slice(&original)?;
    let found = reader.lookup_request_id(id)?;
    let receipt = &found["receipt"];
    let section = if kind == "sweep"
    {
        "design_sweeps"
    }
    else
    {
        "studies"
    };
    let study = &state[section][id.to_string()];
    let snapshot = &study["snapshot"];
    assert_eq!(found["identity"], json!(id));
    assert_eq!(found["head"], state["head"]);
    assert_eq!(found["saved"], state["saved"]);
    assert_eq!(receipt["kind"], "study");
    assert_eq!(receipt["study_type"], kind);
    assert_eq!(receipt["id"], json!(id));
    assert_eq!(receipt["action"], "create");
    assert_eq!(receipt["response_state"], "ready");
    assert_eq!(receipt["state"], "completed");
    assert_eq!(receipt["active"], false);
    assert_eq!(receipt["name"], study["name"]);
    assert_eq!(receipt["input"], snapshot["revision_id"]);
    assert_eq!(receipt["snapshot"], snapshot["snapshot_id"]);
    assert_eq!(receipt["canonical"], snapshot["content_hash"]);
    assert_eq!(receipt["definition_sha"], study["definition"]["sha256"]);
    assert_eq!(receipt["controls"], controls);
    let mut counts = [0; 4];
    for (key, record) in state["study_receipts"].as_object().unwrap()
    {
        let response = &record["response"];
        if response["study_id"] != json!(id)
        {
            continue;
        }
        let query = Query::Key(Uuid::parse_str(key).unwrap());
        let actual = reader.request_report(query)?;
        assert_eq!(actual["identity"], json!(id));
        let item = &actual["receipt"];
        let (index, action) = match response["state"].as_str()
        {
            Some("ready") => (0, "create"),
            Some("running") => (1, "start"),
            Some("resuming") => (2, "resume"),
            Some("cancel_requested") => (3, "cancel"),
            _ => panic!("검수 자료의 접수 응답이 변경됐습니다."),
        };
        counts[index] += 1;
        assert_eq!(item["action"], action);
        assert_eq!(item["response_state"], response["state"]);
        assert_eq!(item["state"], "completed");
        assert_eq!(item["input"], receipt["input"]);
        assert_eq!(item["snapshot"], receipt["snapshot"]);
        assert!(!actual.to_string().contains(key));
        if index == 0
        {
            assert_eq!(actual, found);
            assert_eq!(item["review_hash"], response["review_hash"]);
            assert_eq!(item["baseline_reused"], response["baseline_reused"]);
        }
    }
    let expected = match controls
    {
        1 => [1, 1, 0, 0],
        3 => [1, 1, 1, 1],
        4 => [1, 1, 2, 1],
        _ => panic!("제어 기록 수를 확인하십시오."),
    };
    assert_eq!(counts, expected);
    assert_eq!(fs::read(state_file)?, original);
    Ok(found)
}

/// @brief 완료 후 취소 요청도 취소 성공으로 바꾸지 않고 같은 키의 재전송을 그대로 반환한다.
#[test]
#[ignore = "TRACEWAVE_D23_REPORT에 기존 격자 연구가 필요합니다."]
fn grid_receipts_keep_both_resumes_and_late_cancellation() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let mut project = open_copy("TRACEWAVE_D23_REPORT", folder.path(), "격자 연구",
        "f5486ea861b6601f825cf8ef4896e41085514bab5de9e6d5ca1c9af185e4da11");
    let id = Uuid::parse_str("a7c1b0c6-da93-4d9e-8361-634c9c5185d9").unwrap();
    let found = check_study(&project, id, "grid", 4)?;
    assert_eq!(found["receipt"]["input"], found["head"]);
    let now = 1_800_000_000;
    let epoch = project.issue_epoch(now)?.id;
    let key = " 완료 뒤의 취소 ";
    let method = "study.cancel";
    let digest = canonical_hash(&json!({"method":method,"context":{"project_id":project.id()},"input":{"study_id":id}}))?;
    let request = || StudyControl { method, id, epoch, key, digest: digest.clone() };
    let response = project.control_study(request(), None, false, now + 1)?;
    assert_eq!(response["state"], "completed");
    let reader = project.desktop_request_source();
    let file = reader.path().join(STATE_FILE);
    let before = fs::read(&file)?;
    let report = reader.lookup_request_key(epoch, key)?;
    assert_eq!(report["receipt"]["action"], "cancel");
    assert_eq!(report["receipt"]["response_state"], "completed");
    assert_eq!(report["receipt"]["state"], "completed");
    assert_eq!(report["receipt"]["controls"], 5);
    assert_eq!(report["saved"], found["saved"]);
    assert!(!report.to_string().contains(key));
    assert!(reader.lookup_request_key(epoch, key.trim())?["receipt"].is_null());
    assert!(reader.lookup_request_key(Uuid::new_v4(), key)?["receipt"].is_null());
    assert_eq!(project.control_study(request(), None, false, now + 2)?, response);
    let mut conflict = request();
    conflict.digest = "0".repeat(64);
    assert!(matches!(project.control_study(conflict, None, false, now + 3), Err(Error::Conflict(_))));
    assert_eq!(fs::read(&file)?, before);
    drop(project);
    let lock = reader.path().join(".write.lock");
    let prior = fs::read(&lock)?;
    assert_eq!(reader.lookup_request_key(epoch, key)?, report);
    assert_eq!(fs::read(file)?, before);
    assert_eq!(fs::read(lock)?, prior);
    let reopened = Project::open(reader.path())?;
    assert_eq!(json!(reopened.head()), found["head"]);
    Ok(())
}

/// @brief 같은 기준 전계의 세 연구에서 다른 연구의 제어 횟수나 현재 개정을 가져오지 않는다.
#[test]
#[ignore = "TRACEWAVE_D21_ADAPTIVE에 전계 적응 연구 세 건의 사본이 필요합니다."]
fn adaptive_controls_are_scoped_to_study_not_snapshot() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let source = PathBuf::from(env::var_os("TRACEWAVE_D21_ADAPTIVE").unwrap());
    assert_eq!(crate::canonical::sha256(&fs::read(source.join(STATE_FILE))?),
        "9d9c20feb31ae113df5f34cd52bfbe931c70e3403c4bdc8b11ffe86126ce7192");
    let path = root.path().join("Rust 실제 실행");
    crate::project::recorded_fixture::copy_project(&source, &path);
    let project = Project::open(&path)?;
    for (id, count) in [
        ("6ef06811-c040-4a11-9691-99829c34309b", 1),
        ("bc059628-4310-42a6-9270-e8e082f0d714", 1),
        ("7caa5776-6e5b-491a-bf2b-87ae3d76ad76", 3),
    ]
    {
        let report = check_study(&project, Uuid::parse_str(id).unwrap(), "adaptive", count)?;
        assert_eq!(report["receipt"]["baseline_reused"], true);
        assert_eq!(report["receipt"]["input"], "c4befc78-add6-40c9-9688-11877d1d1699");
        assert_ne!(report["receipt"]["input"], report["head"]);
    }
    Ok(())
}

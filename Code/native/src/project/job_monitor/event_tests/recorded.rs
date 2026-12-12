//! @brief 436의 로그와 진단을 저장 사본에서 열고 실행별 원문 및 재열기 전후 파일을 대조한다.

use super::*;
use crate::canonical::sha256;
use crate::project::recorded_fixture::open_copy;
use std::collections::BTreeMap;

const ENVIRONMENT: &str = "TRACEWAVE_P12_LOGS";
const STATE: &str = "086762f83143625bbbf4f52fc0ba6e2bdfe25d968e80fef92b0a15e363c49d89";
const OLD: &str = "67689ca2-8688-462d-8b0b-d267364ca20a";
const CURRENT: &str = "f4ba667f-9e8e-4c03-b3df-8ccf57dd1064";

/// @brief 실행 중 잠금 파일을 제외하고 모든 일반 파일의 경로와 길이 및 SHA-256을 기록한다.
fn inventory(root: &Path) -> Result<BTreeMap<PathBuf, (usize, String)>>
{
    let mut files = BTreeMap::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop()
    {
        for entry in fs::read_dir(folder)?
        {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir()
            {
                folders.push(entry.path());
            }
            else if kind.is_file() && entry.file_name() != ".write.lock"
            {
                let raw = fs::read(entry.path())?;
                let relative = entry.path().strip_prefix(root).unwrap().to_owned();
                files.insert(relative, (raw.len(), sha256(&raw)));
            }
        }
    }
    Ok(files)
}

/// @brief 같은 길이의 두 openEMS 로그와 같은 해시의 두 NF2FF 로그를 실행별로 구분한다.
#[test]
#[ignore = "TRACEWAVE_P12_LOGS에 436의 진단 검토 사본과 외부 진단이 필요합니다."]
fn recorded_solver_logs_keep_run_and_input_revision() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let project = open_copy(ENVIRONMENT, root.path(), "Rust", STATE);
    let before = inventory(&project.root)?;
    assert_eq!(before.len(), 95);
    let events = project.desktop_job_events();
    assert_eq!(events.len(), 47);
    for (job, revision) in [
        ("7cf1c4c6-4849-40bf-bf78-5560895a37c9", OLD),
        ("89593b31-ae09-4979-a0c5-10f80d13c84b", CURRENT),
    ]
    {
        let preparation = events.iter().filter(|event| event["job_id"] == job).collect::<Vec<_>>();
        assert_eq!(preparation.len(), 3);
        assert!(preparation.iter().all(|event| event["revision"] == revision));
        let diagnostic = project.prepare_desktop_job_diagnostics(Uuid::parse_str(job).unwrap())?;
        let report: Value = serde_json::from_str(diagnostic.content())?;
        assert_eq!(report["job"]["input_revision"], revision);
    }
    let mut paths = Vec::new();
    for (id, run, revision, digest) in [
        ("4d155a44-e31e-44df-ae50-08847ea12821", "cbf6e6ef-ad9c-4126-9f68-df341aa482cf", OLD,
            "77b3b4619c00dad8dfd6fd1cf16bd462bb59523233f442cf7da874c2a4efe186"),
        ("d57d8c37-bd48-4eaa-b951-8c7d20bc340c", "d5a8319d-3cdc-4103-a9be-d90970276384", CURRENT,
            "a8cbf6aaed68d931ceeed81bc64846bc0f8196d1d0a38ca1ecc81e0147a593e0"),
    ]
    {
        let job = Uuid::parse_str(id).unwrap();
        let detail = project.desktop_job_detail(job)?;
        let logs = detail["sealed_logs"].as_array().unwrap();
        assert_eq!(logs.len(), 2);
        let rows = events.iter().filter(|event| event["job_id"] == id).collect::<Vec<_>>();
        assert_eq!(rows.len(), 5);
        assert!(rows.iter().all(|row| row["run_id"] == run && row["revision"] == revision));
        for (relative, bytes, hash) in [
            ("excitation-1/native.log", 1776, digest),
            ("excitation-1/nf2ff.log", 283, "8e41731efc21bd72632a81a1dc144728de58e5e5706178bfa09230527e1129ef"),
        ]
        {
            assert!(logs.contains(&json!(relative)));
            let (raw, reference) = project.desktop_job_log(job, relative)?;
            assert_eq!(reference["uri"], format!("projects/Rust/runs/{run}/{relative}"));
            assert_eq!(reference["bytes"], bytes);
            assert_eq!(reference["sha256"], hash);
            assert_eq!(raw.len(), bytes);
            assert_eq!(sha256(&raw), hash);
            let file = project.root.join("runs").join(run).join(relative);
            assert_eq!(fs::read(&file)?, raw);
            if relative == "excitation-1/native.log"
            {
                paths.push((job, file, raw));
            }
        }
        assert!(matches!(project.desktop_job_log(job, "case.json"), Err(Error::MissingArtifact(_))));
    }
    let (old_job, _, old) = &paths[0];
    let (current_job, target, current) = &paths[1];
    fs::write(target, old)?;
    assert!(matches!(project.desktop_job_log(*current_job, "excitation-1/native.log"), Err(Error::Integrity(_))));
    assert_eq!(&project.desktop_job_log(*old_job, "excitation-1/native.log")?.0, old);
    fs::write(target, current)?;
    let path = project.root.clone();
    drop(project);
    let reopened = Project::open(&path)?;
    assert_eq!(reopened.desktop_job_events(), events);
    assert_eq!(inventory(&path)?, before);
    Ok(())
}

/// @brief 과거 진단의 실행·취소 근거를 보존하며 검토했던 내용만 외부에 새로 저장한다.
/// @details JSON 키 순서는 달라도 같은 환경에서 모든 필드가 같아야 하며, 각 사본의 바이트는 따로 대조한다.
#[test]
#[ignore = "TRACEWAVE_P12_LOGS에 436의 진단 검토 사본과 외부 진단이 필요합니다."]
fn recorded_diagnostics_preserve_selected_event_and_original_bytes() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let project = open_copy(ENVIRONMENT, root.path(), "Rust", STATE);
    let before = inventory(&project.root)?;
    let id = Uuid::parse_str("3992f8db-be4d-4c80-ad6d-1dc9b3a74bb7").unwrap();
    let review = project.prepare_desktop_job_diagnostics(id)?;
    let original = PathBuf::from(std::env::var_os(ENVIRONMENT).unwrap()).join("외부 진단/실제로 검토한 진단.json");
    let raw = fs::read(&original)?;
    assert_eq!(sha256(&raw), "fbbd02bd99a98017b6d93f951c1e6d6f1c392e68b4b16f9e548eeff804a6dd36");
    let archived: Value = serde_json::from_slice(&raw)?;
    let current: Value = serde_json::from_str(review.content())?;
    for field in ["schema", "project", "job", "events"]
    {
        assert_eq!(current[field], archived[field]);
    }
    if current["runtime"] == archived["runtime"]
    {
        assert_eq!(current, archived);
    }
    let requested = project.desktop_job_events().into_iter()
        .find(|row| row["job_id"] == json!(id) && row["seq"] == 3).unwrap();
    assert_eq!(requested["state"], "cancel_requested");
    assert_eq!(current["job"]["state"], "cancelled");
    assert_eq!(current["events"][3]["process_id"], 16496);
    assert_eq!(current["events"][3]["termination_confirmed"], true);
    assert_eq!(current["events"][3]["native_reap_ms"], 13.5985);
    let forbidden = project.root.join(review.file_name());
    assert!(matches!(review.save_to(&forbidden), Err(Error::Conflict(_))));
    assert!(!forbidden.exists());
    let saved = root.path().join("진단 검토 사본.json");
    review.save_to(&saved)?;
    assert!(matches!(review.save_to(&saved), Err(Error::Conflict(_))));
    assert_eq!(fs::read(&saved)?, review.content().as_bytes());
    assert_eq!(fs::read(original)?, raw);
    assert_eq!(inventory(&project.root)?, before);
    Ok(())
}

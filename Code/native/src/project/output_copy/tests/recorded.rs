//! @brief 438의 제조 묶음 정상 발행과 손상 차단 기록을 임시 사본에서 검증한다.

use super::*;
use crate::project::recorded_fixture::open_copy;

mod publication;
mod scope;

const ENVIRONMENT: &str = "TRACEWAVE_S50_JOB";
const SAVED: &str = "7a686e03-376d-43e0-8087-bbfad599eec3";
const ORIGINAL: &str = "63ff8ba1-b32f-426b-a78d-c2dd055a48a2";
const MANIFEST: &str = "0a1d8aeaa0b6508377f08101f2ae7f6c8f8d2ad561211c194b150ff684204995";

/// @brief 승인 당시 상태 파일을 확인하고 하위 폴더 이름을 유지한 독립 사본만 연다.
fn recording(base: &Path, case: &str) -> Result<Project>
{
    let digest = match case
    {
        "정상" => "af6798bc17f0331c1205d2f2e5f53a336be45d34557feb6af1133f1013997983",
        "손상 차단" => "35609a4a844d820742ef6a2b496db524f548df195a8a84c30054ff138418bde8",
        _ => panic!("검수할 승인 사본 이름이 필요합니다."),
    };
    fs::create_dir(base.join(case))?;
    let project = open_copy(ENVIRONMENT, base, &format!("{case}/Project"), digest);
    assert_eq!(project.saved_revision().to_string(), SAVED);
    assert_eq!(project.head(), project.saved_revision());
    Ok(project)
}

/// @brief ZIP의 순서와 길이, 압축 여부, 실제 바이트를 원래 매니페스트 및 등록 파일과 대조한다.
fn check_members(project: &Project, item: &Value, bytes: &[u8]) -> Result<()>
{
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    assert_eq!(zip.len(), 10);
    let manifest = &item["manifest"];
    let records = manifest["files"].as_array().unwrap();
    let artifacts = item["result"]["artifacts"].as_array().unwrap();
    assert_eq!(records.len(), 9);
    assert_eq!(artifacts.len(), 10);
    for index in 0..zip.len()
    {
        let name = records.get(index).map_or("manifest.json", |record| record["path"].as_str().unwrap());
        let mut member = zip.by_index(index).unwrap();
        assert_eq!(member.name(), name);
        assert_eq!(member.compression(), CompressionMethod::Stored);
        let mut raw = Vec::new();
        member.read_to_end(&mut raw)?;
        let uri = format!("{}/artifacts/{}/{name}", project.api_path()?, manifest["run_id"].as_str().unwrap());
        let reference = artifacts.iter().find(|row| row["uri"] == uri).unwrap();
        assert_eq!(reference["bytes"], raw.len());
        assert_eq!(reference["sha256"], sha256(&raw));
        assert_eq!(raw, project.read_artifact_reference(reference, MAX_FILE_BYTES)?);
    }
    Ok(())
}

/// @brief 승인 ZIP과 바이트 일치, 외부 기존 경로와 프로젝트 안 저장의 차단을 검증한다.
#[test]
#[ignore = "TRACEWAVE_S50_JOB에 438 정상 승인 프로젝트와 원본 ZIP이 필요합니다."]
fn approved_archive_is_identical_and_never_replaces_an_existing_path() -> Result<()>
{
    let base = tempfile::tempdir()?;
    let project = recording(base.path(), "정상")?;
    let id = Uuid::parse_str(ORIGINAL).unwrap();
    let state = fs::read(project.root.join(STATE_FILE))?;
    for (old, digest) in [
        ("247ce9a6-f05b-427b-b927-4692b8125ec9", "db6f8f4eea997eb77ead54d1711874bd1e63c3bc116e186a97fcae9027b5a604"),
        ("bed57c1b-ee33-4140-b832-17a94527018b", "5e3fc374865888021ecb805c46eff65dbbfc756c9560ce638f4e431685423f28"),
    ]
    {
        project.desktop_pcb_copy(Uuid::parse_str(old).unwrap(), digest)?;
    }
    let item = project.export_get(id)?;
    assert_eq!(item["report"]["reader"]["files"], 7);
    assert_eq!(item["report"]["reader"]["holes"], 4);
    let source = PathBuf::from(std::env::var_os(ENVIRONMENT).unwrap()).join("정상/시안72-제조묶음.zip");
    let approved = fs::read(source)?;
    assert_eq!(approved.len(), 64_647);
    assert_eq!(sha256(&approved), "ebb575302644c3f1e8738ef0b2060641edba0f4b67cc40dd1011eb2114efbbef");
    let path = base.path().join("시안 72 제조 묶음.zip");
    project.desktop_pcb_copy(id, MANIFEST)?.save_to(&path)?;
    let bytes = fs::read(&path)?;
    assert_eq!(bytes, approved);
    check_members(&project, &item, &bytes)?;
    let existing = base.path().join("기존 사용자 파일.zip");
    fs::write(&existing, b"prior content")?;
    let inside = project.root.join("금지한 사본.zip");
    for target in [&path, &existing, &inside]
    {
        assert!(matches!(project.desktop_pcb_copy(id, MANIFEST)?.save_to(target), Err(Error::Conflict(_))));
    }
    assert_eq!(fs::read(path)?, approved);
    assert_eq!(fs::read(existing)?, b"prior content");
    assert!(!inside.exists());
    assert_eq!(fs::read(project.root.join(STATE_FILE))?, state);
    Ok(())
}

/// @brief 등록 파일의 내용과 해시가 그대로여도 발행자·식별자·판정 근거가 달라지면 ZIP을 거절한다.
#[test]
#[ignore = "TRACEWAVE_S50_JOB에 438 정상 승인 프로젝트가 필요합니다."]
fn copy_rejects_registration_or_report_drift_even_when_file_hashes_match() -> Result<()>
{
    let base = tempfile::tempdir()?;
    let mut project = recording(base.path(), "정상")?;
    let state = fs::read(project.root.join(STATE_FILE))?;
    let id = Uuid::parse_str(ORIGINAL).unwrap();
    let key = *project.state.jobs.iter().find(|(_, job)| job.id == id).unwrap().0;
    let original = project.state.jobs[&key].events.last().unwrap()["operation_result"].clone();
    for (path, changed) in [
        ("/artifacts/0/producer", json!("다른 발행기")),
        ("/artifacts/0/artifact_id", json!(Uuid::new_v4())),
        ("/artifacts/0/status", json!("passed_profile")),
        ("/artifacts/9/media_type", json!("text/plain")),
        ("/manufacturing_verified", json!(true)),
        ("/verification/reader/holes", json!(5)),
    ]
    {
        let mut altered = original.clone();
        *altered.pointer_mut(path).unwrap() = changed;
        project.state.jobs.get_mut(&key).unwrap().events.last_mut().unwrap()["operation_result"] = altered;
        assert!(matches!(project.desktop_pcb_copy(id, MANIFEST), Err(Error::Integrity(_))), "{path}");
    }
    let mut reordered = original;
    reordered["artifacts"].as_array_mut().unwrap().reverse();
    project.state.jobs.get_mut(&key).unwrap().events.last_mut().unwrap()["operation_result"] = reordered;
    project.desktop_pcb_copy(id, MANIFEST)?;
    assert_eq!(fs::read(project.root.join(STATE_FILE))?, state);
    Ok(())
}

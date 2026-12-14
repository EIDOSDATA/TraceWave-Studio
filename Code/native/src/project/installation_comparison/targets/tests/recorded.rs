//! @brief 두 실행에서 서로 다른 시점에 저장된 세 평가의 원본과 현재 목표를 구별한다.

use super::*;
use crate::canonical::sha256;
use crate::project::recorded_fixture::copy_project;
use std::path::PathBuf;

const FIRST: &str = "aeca5e56-21e0-5be0-9d26-8e0b416cad01";
const SECOND: &str = "fcc2662b-aad3-56b2-a621-cdc5fa304670";
const OTHER: &str = "6b2f7380-393f-5c66-944d-9ade81f13331";

/// @brief 평가 ID로 원래 파일을 찾아 당시 목표, 판정, 현재 목표 개정과 파일 지문을 대조한다.
fn check_record(project: &Project, view: &Value, id: &str, revision: &str, status: &str) -> Result<()>
{
    let row = view["assessments"].as_array().unwrap().iter().find(|row| row["id"] == id).unwrap();
    let file = project.root.join("projects/격자 방사 연구/network").join(id).join("assessment.json");
    let bytes = fs::read(file)?;
    let original: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(row["target_revision_id"], revision);
    assert_eq!(row["current_target_revision"], "5632672b-69c0-4e91-8492-ca4be32f9064");
    assert_eq!(row["target_changed"], true);
    assert_eq!(row["status"], status);
    assert_eq!(row["target_original"], original["evidence"]["target_original"]);
    assert_eq!(row["sha256"], original["target_hash"]);
    assert_eq!(row["assessment_sha256"], sha256(&bytes));
    Ok(())
}

/// @brief A의 평가 파일만 손상시키면 A는 거부하고 B는 동일한 판정을 계속 읽을 수 있어야 한다.
#[test]
#[ignore = "TRACEWAVE_INSTALLATION_HISTORY에 세 평가가 있는 격자 방사 연구 프로젝트가 필요합니다."]
fn approved_installation_targets_reopen_three_assessments() -> Result<()>
{
    let source = PathBuf::from(std::env::var_os("TRACEWAVE_INSTALLATION_HISTORY").unwrap());
    let state = fs::read(source.join("state.json"))?;
    assert_eq!(sha256(&state), "220c2208b914a73f744682736750adc62dd5ecb84c47a5ba675c097572f7da48");
    let root = tempfile::tempdir()?;
    let copy = root.path().join("격자 방사 연구");
    copy_project(&source, &copy);
    let project = Project::open(&copy)?;
    let before = fs::read(copy.join("state.json"))?;
    let runs = ["393874f0-eda9-43a6-a51b-5002e63d7fdb", "dc73a065-7fa8-40d9-9b8a-8144bc7da59b"];
    let originals = runs.map(|run| project.describe_result(&json!({"kind":"solver","artifact_id":run})).unwrap());
    let report = project.compare_installation(&originals)?;
    let a = project.installation_targets(&report, 0)?;
    let b = project.installation_targets(&report, 1)?;
    assert_eq!(a["targets"], json!([]));
    assert_eq!(b["targets"], json!([]));
    assert_eq!(a["assessments"].as_array().unwrap().len(), 2);
    assert_eq!(b["assessments"].as_array().unwrap().len(), 1);
    check_record(&project, &a, FIRST, "60af6f15-93cd-4ea6-a99d-93057bd2710c", "fail")?;
    check_record(&project, &a, SECOND, "bedf29c8-0ef6-490b-990a-9e4767f0b69e", "conditional")?;
    check_record(&project, &b, OTHER, "bedf29c8-0ef6-490b-990a-9e4767f0b69e", "conditional")?;
    let relative = PathBuf::from("projects/격자 방사 연구/network").join(FIRST).join("assessment.json");
    let target = copy.join(&relative);
    let bytes = fs::read(&target)?;
    let mut damaged = bytes.clone();
    damaged[0] ^= 1;
    fs::write(&target, damaged)?;
    assert!(matches!(project.installation_targets(&report, 0), Err(Error::Integrity(_))));
    assert_eq!(project.installation_targets(&report, 1)?, b);
    fs::write(&target, &bytes)?;
    assert_eq!(project.installation_targets(&report, 0)?, a);
    assert_eq!(fs::read(copy.join("state.json"))?, before);
    assert_eq!(fs::read(source.join("state.json"))?, state);
    assert_eq!(fs::read(source.join(relative))?, bytes);
    Ok(())
}

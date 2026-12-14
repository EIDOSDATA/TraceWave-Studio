//! @brief 실제 적용 기록의 전송 ID, 분석 작업과 편집 명령이 각기 다른 조회 대상을 유지하는지 확인한다.

use super::*;
use crate::project::recorded_fixture::open_copy;

/// @brief 직접 봉인한 IPC 원문에는 공개 전송 접수가 없고 분석과 적용 개정만 연결된다.
#[test]
#[ignore = "TRACEWAVE_UI01_PCB_DESKTOP에 Windows GPUI PCB 원문 적용 검사 01 사본이 필요합니다."]
fn directly_sealed_ipc_has_no_public_transfer_receipts() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let project = open_copy("TRACEWAVE_UI01_PCB_DESKTOP", root.path(), "독립 설계",
        "294aa50a9e3165178dfe93396933d38cf075dd3dea278470a6e9a8715dd56784");
    let id = Uuid::parse_str("85a67304-3d48-4c4d-b61c-f513b985bcf3").unwrap();
    let reader = project.desktop_request_source();
    drop(project);
    let file = reader.path().join(STATE_FILE);
    let before = fs::read(&file)?;
    let report = reader.lookup_request_id(id)?;
    let receipt = &report["receipt"];
    assert_eq!(receipt["kind"], "pcb");
    assert_eq!(receipt["action"], "desktop");
    assert!(receipt["response"].is_null());
    assert_eq!(receipt["state"], "sealed");
    assert_eq!(receipt["receipts"], 0);
    assert_eq!(receipt["chunks"], 0);
    assert_eq!(receipt["received"], 4074);
    assert_eq!(receipt["complete"], true);
    assert_eq!(receipt["parse_state"], "completed");
    assert_eq!(receipt["input"], "03031abd-9c37-4033-afad-21407ad2f8da");
    assert_eq!(receipt["applied_revision"], report["saved"]);
    let command = Uuid::parse_str("6cca6438-e4cb-4903-8b9a-7e01cc945d94").unwrap();
    let edit = reader.lookup_request_id(command)?;
    assert_eq!(edit["receipt"]["kind"], "edit");
    assert_eq!(edit["receipt"]["revision"], receipt["applied_revision"]);
    let mut state: Value = serde_json::from_slice(&before)?;
    let upload = &mut state["pcb_imports"][id.to_string()];
    let source = reader.path().join(upload["source_files"][0]["artifact"]["uri"].as_str().unwrap());
    let bytes = fs::read(&source)?;
    let mut damaged = bytes.clone();
    damaged[0] ^= 1;
    fs::write(&source, &damaged)?;
    assert!(matches!(reader.lookup_request_id(id), Err(Error::Integrity(_))));
    assert_eq!(fs::read(&source)?, damaged);
    fs::write(&source, &bytes)?;
    assert_eq!(reader.lookup_request_id(id)?, report);
    assert_eq!(fs::read(&file)?, before);
    upload["applied_revision"] = receipt["input"].clone();
    fs::write(&file, serde_json::to_vec(&state)?)?;
    assert!(matches!(reader.lookup_request_id(id), Err(Error::Integrity(_))));
    Ok(())
}

/// @brief 공개 전송 96조각의 분석 입력과 과거 적용 개정을 이후 저장한 개정으로 대체하지 않는다.
#[test]
#[ignore = "TRACEWAVE_UI01_PCB_TRANSFER에 PCB 최대 TI 실제 적용 사본이 필요합니다."]
fn transferred_zip_retains_its_original_application_revision() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let project = open_copy("TRACEWAVE_UI01_PCB_TRANSFER", root.path(), "Rust IPC 보존 작업",
        "ce235b97645ea3f40636e25dc247655a793290ec2a506c58f412bd52ec1573a6");
    let reader = project.desktop_request_source();
    drop(project);
    let file = reader.path().join(STATE_FILE);
    let before = fs::read(&file)?;
    let id = Uuid::parse_str("4c0e29dc-1364-4cdc-81f2-26e4087d1c42").unwrap();
    let report = reader.lookup_request_id(id)?;
    let receipt = &report["receipt"];
    assert_eq!(receipt["action"], "begin");
    assert_eq!(receipt["response"]["status"], "uploading");
    assert_eq!(receipt["state"], "sealed");
    assert_eq!(receipt["receipts"], 97);
    assert_eq!(receipt["chunks"], 96);
    assert_eq!(receipt["received"], 779291);
    assert_eq!(receipt["complete"], true);
    assert_eq!(receipt["files"][0]["sha256"], "6f96cc25788f2f079e80fb9847c51234c8597367f36acee21f09dad0aec5cf04");
    assert_eq!(receipt["input"], "951a5d50-c7ef-43a9-a024-4cf9eb1e744b");
    assert_eq!(receipt["parse_state"], "completed");
    assert_eq!(receipt["applied_revision"], "d3a7a2b1-a2a0-4e20-be99-d6ca6105b104");
    assert_eq!(report["saved"], "b8e22548-8e2a-4b9d-8a51-17639a79a97b");
    let job = reader.lookup_request_id(Uuid::parse_str("60d0ee77-661e-437a-8a27-ccca6e381fae").unwrap())?;
    assert_eq!(job["receipt"]["kind"], "job");
    assert_eq!(job["identity"], receipt["parse_job_id"]);
    assert_eq!(job["receipt"]["input"], receipt["input"]);
    assert_eq!(fs::read(file)?, before);
    Ok(())
}

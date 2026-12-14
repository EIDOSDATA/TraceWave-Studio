//! @brief 임시 사본에서만 첨부를 등록하고 원래 요청과 보존 파일을 바꾼 경우를 구분한다.

use super::*;
use crate::project::{RETENTION_SECONDS, STATE_FILE, external_key, recorded_fixture::copy_project};
use crate::{DesktopRecoveryPreview, Project};

mod restored;

const KEY: &str = "  첨부 응답 확인  ";
const RAW: &[u8] = b"synthetic fixture\r\n";

/// @brief 외부 업로드나 계측 없이 자체 생성한 바이트로 최초 등록 입력을 만든다.
fn input() -> Value
{
    json!({
        "name":"합성 시료 설명.txt", "role":"specimen", "media_type":"text/plain",
        "content_base64":STANDARD.encode(RAW), "sha256":sha256(RAW),
    })
}

/// @brief 빈 프로젝트에 측정 자료 적용 없이 첨부 한 건만 접수한다.
fn create(path: &Path) -> Result<(Project, Uuid, Value)>
{
    let initial = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/initial.json"));
    let mut project = Project::create(path, &serde_json::from_slice(initial)?)?;
    let epoch = project.issue_epoch(100)?.id;
    let response = project.add_measurement_attachment(epoch, KEY, &input(), 101)?;
    Ok((project, epoch, response))
}

/// @brief 같은 키 재전송과 별도 접수를 구별하고 공개 만료 판정과 조회 전후의 원문을 보존한다.
#[test]
fn replay_and_lookup_preserve_attachment_without_editing_measurements() -> Result<()>
{
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("측정 첨부");
    let (mut project, epoch, response) = create(&path)?;
    let id = receipt_id(&response)?;
    let file = path.join(STATE_FILE);
    let first = fs::read(&file)?;
    let reader = project.desktop_request_source();
    let report = reader.lookup_request_key(epoch, KEY)?;
    assert_eq!(reader.lookup_request_id(id)?, report);
    assert_eq!(report["identity"], json!(id));
    assert_eq!(report["receipt"], json!({
        "kind":"attachment", "profile":"rfad.measurement-workspace/0.1", "id":id, "input":null,
        "name":"합성 시료 설명.txt", "role":"specimen", "media_type":"text/plain",
        "bytes":RAW.len(), "sha256":sha256(RAW), "receipts":1,
    }));
    assert!(reader.lookup_request_key(epoch, KEY.trim())?["receipt"].is_null());
    assert!(reader.lookup_request_key(Uuid::new_v4(), KEY)?["receipt"].is_null());
    assert!(reader.lookup_request_id(Uuid::new_v4())?["receipt"].is_null());
    assert_eq!(project.add_measurement_attachment(epoch, KEY, &input(), 102)?, response);
    let mut changed = input();
    changed["role"] = json!("other");
    assert!(matches!(project.add_measurement_attachment(epoch, KEY, &changed, 103), Err(Error::Conflict(_))));
    assert_eq!(fs::read(&file)?, first);
    assert_eq!(project.add_measurement_attachment(epoch, "별도 접수", &input(), 104)?, response);
    let before = fs::read(&file)?;
    let expires = 101 + RETENTION_SECONDS;
    assert_eq!(project.measurement_receipt(epoch, KEY, expires - 1)?["response"], response);
    assert_eq!(project.measurement_receipt(epoch, KEY, expires)?["status"], "expired");
    assert!(matches!(project.add_measurement_attachment(epoch, KEY, &input(), expires), Err(Error::IdempotencyExpired(_))));
    let history = reader.lookup_request_id(id)?;
    assert_eq!(history["receipt"]["receipts"], 2);
    assert_eq!(history["head"], report["head"]);
    assert_eq!(history["saved"], report["saved"]);
    assert_eq!(project.revision_ids().count(), 1);
    assert_eq!(fs::read(&file)?, before);
    let copies = tempfile::tempdir()?;
    let copy = copies.path().join("측정 첨부");
    copy_project(&path, &copy);
    let preview = DesktopRecoveryPreview::read(&copy)?;
    assert_eq!(preview.lookup_request_key(&copy, epoch, KEY)?, history);
    assert_eq!(fs::read(copy.join(STATE_FILE))?, before);
    assert!(!copy.join(".write.lock").exists());
    assert_eq!(fs::read(copy.join(response["artifact"]["uri"].as_str().unwrap()))?, RAW);
    Ok(())
}

/// @brief 접수 정보·소유자·등록 설명 및 다른 명령과의 키 충돌을 어느 조회 방식으로도 승인하지 않는다.
#[test]
fn mismatched_response_descriptor_owner_and_ambiguous_key_are_rejected() -> Result<()>
{
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("첨부 대조");
    let (project, epoch, response) = create(&path)?;
    let reader = project.desktop_request_source();
    drop(project);
    let id = receipt_id(&response)?;
    let key = external_key(epoch, KEY)?.to_string();
    let file = path.join(STATE_FILE);
    let original: Value = serde_json::from_slice(&fs::read(&file)?)?;
    let check = |data: Value| -> Result<()>
    {
        let bytes = serde_json::to_vec(&data)?;
        fs::write(&file, &bytes)?;
        assert!(matches!(reader.lookup_request_key(epoch, KEY), Err(Error::Integrity(_))));
        assert!(matches!(reader.lookup_request_id(id), Err(Error::Integrity(_))));
        assert_eq!(fs::read(&file)?, bytes);
        Ok(())
    };
    for (field, value) in [
        ("project_id", json!(Uuid::new_v4())), ("attachment_id", json!(Uuid::new_v4())),
        ("id", json!(Uuid::new_v4())), ("name", json!("다른 첨부")), ("media_type", json!("image/png")),
    ]
    {
        let mut data = original.clone();
        data["measurement_receipts"][&key]["response"][field] = value;
        check(data)?;
    }
    let mut data = original.clone();
    data["measurement_receipts"][&key]["digest"] = json!("0".repeat(64));
    check(data)?;
    let mut data = original.clone();
    data["measurement_attachments"] = json!({});
    check(data)?;
    let mut data = original.clone();
    data["measurement_attachments"][id.to_string()]["role"] = json!("calibration");
    data["measurement_receipts"][&key]["response"]["role"] = json!("calibration");
    check(data)?;
    let mut data = original.clone();
    let other = json!(format!("projects/다른 사본/measurement-attachments/{id}/source.bin"));
    data["measurement_attachments"][id.to_string()]["artifact"]["uri"] = other.clone();
    data["measurement_receipts"][&key]["response"]["artifact"]["uri"] = other;
    check(data)?;
    for collection in ["cancellations", "study_receipts"]
    {
        let mut data = original.clone();
        data[collection] = original["measurement_receipts"].clone();
        check(data)?;
    }
    let mut data = original;
    data["measurement_receipts"] = json!({});
    fs::write(&file, serde_json::to_vec(&data)?)?;
    assert!(matches!(reader.lookup_request_id(id), Err(Error::Integrity(_))));
    Ok(())
}

/// @brief 다른 프로젝트의 등록과 원문을 같은 이름의 폴더에 복사해도 프로젝트별 첨부 ID를 다시 대조한다.
#[test]
fn copied_attachment_cannot_claim_another_project() -> Result<()>
{
    let original = tempfile::tempdir()?;
    let path = original.path().join("같은 폴더명");
    let (project, epoch, response) = create(&path)?;
    let id = receipt_id(&response)?;
    let copy = tempfile::tempdir()?;
    let target = copy.path().join("같은 폴더명");
    let mut document = project.read_revision(project.head())?;
    document["project_id"] = json!(Uuid::new_v4());
    let other = Project::create(&target, &document)?;
    let reader = other.desktop_request_source();
    let other_id = other.id();
    drop(other);
    copy_project(&path.join("projects"), &target.join("projects"));
    let original: Value = serde_json::from_slice(&fs::read(path.join(STATE_FILE))?)?;
    let file = target.join(STATE_FILE);
    let mut data: Value = serde_json::from_slice(&fs::read(&file)?)?;
    data["measurement_attachments"] = original["measurement_attachments"].clone();
    data["measurement_receipts"] = original["measurement_receipts"].clone();
    data["measurement_receipts"][external_key(epoch, KEY)?.to_string()]["response"]["project_id"] = json!(other_id);
    let bytes = serde_json::to_vec(&data)?;
    fs::write(&file, &bytes)?;
    assert!(matches!(reader.lookup_request_key(epoch, KEY), Err(Error::Integrity(_))));
    assert!(matches!(reader.lookup_request_id(id), Err(Error::Integrity(_))));
    assert_eq!(fs::read(file)?, bytes);
    Ok(())
}

/// @brief 원문 길이·내용 변경과 보존 폴더 누락을 구분하며 조회가 파일이나 폴더를 복구하지 않는다.
#[test]
fn missing_or_corrupt_source_is_never_recreated() -> Result<()>
{
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("원문 변경");
    let (project, epoch, response) = create(&path)?;
    let reader = project.desktop_request_source();
    drop(project);
    let state = fs::read(path.join(STATE_FILE))?;
    let file = path.join(response["artifact"]["uri"].as_str().unwrap());
    for bytes in [vec![1; RAW.len()], vec![1; RAW.len() + 1], vec![1; RAW.len() - 1]]
    {
        fs::write(&file, &bytes)?;
        assert!(matches!(reader.lookup_request_key(epoch, KEY), Err(Error::Integrity(_))));
        assert_eq!(fs::read(&file)?, bytes);
    }
    let folder = file.parent().unwrap();
    fs::rename(folder, temp.path().join("다른 위치"))?;
    assert!(matches!(reader.lookup_request_key(epoch, KEY), Err(Error::MissingArtifact(_))));
    assert!(!folder.exists());
    assert_eq!(fs::read(path.join(STATE_FILE))?, state);
    Ok(())
}

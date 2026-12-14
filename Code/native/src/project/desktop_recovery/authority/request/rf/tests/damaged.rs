//! @brief 캠페인과 보고서의 원문 또는 귀속 정보가 바뀌면 이전 성공 상태를 다시 사용하지 않는다.

use super::*;

/// @brief 정의, 입력 스냅샷과 첫 판정을 차례로 손상·누락시킨다. 두 번째 판정만 정상이어도 원본을 대체하지 않는다.
#[test]
fn all_evidence_must_survive_even_after_a_later_assessment() -> Result<()>
{
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("과거 판정");
    let (mut project, epoch, id, _, _) = campaign(&path, None)?;
    let input = json!({"validation_id":id});
    send(&mut project, epoch, ASSESS, "rf.validation.assess", &input, None, 103)?;
    send(&mut project, epoch, "새 판정", "rf.validation.assess", &input, None, 104)?;
    let reader = project.desktop_request_source();
    drop(project);
    let before = fs::read(path.join(STATE_FILE))?;
    let state: Value = serde_json::from_slice(&before)?;
    let record = &state["rf_validations"][id.to_string()];
    let original = reader.lookup_request_id(id)?;
    let first = reader.lookup_request_key(epoch, ASSESS)?;
    for reference in [&record["definition"], &record["snapshot"]["artifact"], &record["reports"][0]["artifact"]]
    {
        let file = path.join(reference["uri"].as_str().unwrap());
        let bytes = fs::read(&file)?;
        let mut changed = bytes.clone();
        changed[0] ^= 1;
        fs::write(&file, &changed)?;
        assert!(matches!(reader.lookup_request_id(id), Err(Error::Integrity(_))));
        assert!(matches!(reader.lookup_request_key(epoch, ASSESS), Err(Error::Integrity(_))));
        assert_eq!(fs::read(&file)?, changed);
        fs::remove_file(&file)?;
        assert!(matches!(reader.lookup_request_id(id), Err(Error::MissingArtifact(_))));
        assert!(matches!(reader.lookup_request_key(epoch, "새 판정"), Err(Error::MissingArtifact(_))));
        assert!(!file.exists());
        fs::write(&file, &bytes)?;
        assert_eq!(reader.lookup_request_id(id)?, original);
        assert_eq!(reader.lookup_request_key(epoch, ASSESS)?, first);
    }
    assert_eq!(fs::read(path.join(STATE_FILE))?, before);
    Ok(())
}

/// @brief 다른 종류의 요청 키가 겹치거나 접수와 보고서의 연결이 달라진 사본을 자동 복구하지 않는다.
#[test]
fn altered_receipts_cannot_reassign_or_duplicate_an_assessment() -> Result<()>
{
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("판정 귀속");
    let (mut project, epoch, id, _, _) = campaign(&path, None)?;
    send(&mut project, epoch, ASSESS, "rf.validation.assess", &json!({"validation_id":id}), None, 103)?;
    let reader = project.desktop_request_source();
    drop(project);
    let file = path.join(STATE_FILE);
    let before = fs::read(&file)?;
    let original: Value = serde_json::from_slice(&before)?;
    let key = external_key(epoch, ASSESS)?.to_string();
    let validation = id.to_string();
    let check = |state: Value| -> Result<()>
    {
        let bytes = serde_json::to_vec(&state)?;
        fs::write(&file, &bytes)?;
        assert!(matches!(reader.lookup_request_id(id), Err(Error::Integrity(_))));
        assert!(matches!(reader.lookup_request_key(epoch, ASSESS), Err(Error::Integrity(_))));
        assert_eq!(fs::read(&file)?, bytes);
        Ok(())
    };
    let mut state = original.clone();
    state["rf_validation_receipts"][&key]["digest"] = json!("0".repeat(64));
    check(state)?;
    let mut state = original.clone();
    state["rf_validation_receipts"][&key]["response"]["validation_id"] = json!(Uuid::new_v4());
    check(state)?;
    let mut state = original.clone();
    state["rf_validation_receipts"][Uuid::new_v4().to_string()] = original["rf_validation_receipts"][&key].clone();
    check(state)?;
    let mut state = original.clone();
    state["rf_validation_receipts"].as_object_mut().unwrap().remove(&external_key(epoch, CREATE)?.to_string());
    check(state)?;
    let mut state = original.clone();
    state["rf_validations"][&validation]["reports"][0]["status"] = json!("passed");
    state["rf_validation_receipts"][&key]["response"]["status"] = json!("passed");
    check(state)?;
    let mut state = original.clone();
    state["rf_validations"][&validation]["snapshot"]["project_id"] = json!(Uuid::new_v4());
    check(state)?;
    let mut state = original.clone();
    state["study_receipts"][&key] = original["rf_validation_receipts"][&key].clone();
    let bytes = serde_json::to_vec(&state)?;
    fs::write(&file, &bytes)?;
    assert!(matches!(reader.lookup_request_key(epoch, ASSESS), Err(Error::Integrity(_))));
    assert_eq!(fs::read(&file)?, bytes);
    fs::write(&file, before)?;
    assert_eq!(reader.lookup_request_id(id)?["receipt"]["controls"], 2);
    Ok(())
}

//! @brief 원본과 분리된 임시 사본에서만 영수증 충돌과 원문 훼손을 재현한다.

use super::*;

/// @brief 응답만 남은 고아 등록과 알 수 없는 연구 ID를 구별한다.
#[test]
fn missing_study_is_not_an_unregistered_request() -> Result<()>
{
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("접수 사본");
    let raw = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/initial.json"));
    let project = Project::create(&path, &serde_json::from_slice(raw)?)?;
    let reader = project.desktop_request_source();
    drop(project);
    let lock = path.join(".write.lock");
    let prior = fs::read(&lock)?;
    let id = Uuid::new_v4();
    let key = " 응답만 남은 연구 ";
    let epoch = Uuid::new_v4();
    assert!(reader.lookup_request_id(id)?["receipt"].is_null());
    assert!(reader.lookup_request_key(epoch, key)?["receipt"].is_null());
    let file = path.join(STATE_FILE);
    let mut data: Value = serde_json::from_slice(&fs::read(&file)?)?;
    let registration = external_key(epoch, key)?.to_string();
    data["study_receipts"][&registration] = json!({
        "response":{"study_id":id,"state":"ready","snapshot":{}},
        "digest":"3".repeat(64),"expires_at":1000,
    });
    let bytes = serde_json::to_vec(&data)?;
    fs::write(&file, &bytes)?;
    assert!(matches!(reader.lookup_request_id(id), Err(Error::Integrity(_))));
    assert!(matches!(reader.lookup_request_key(epoch, key), Err(Error::Integrity(_))));
    assert_eq!(fs::read(file)?, bytes);
    assert_eq!(fs::read(lock)?, prior);
    drop(crate::project::lock(&path)?);
    Ok(())
}

/// @brief 원래 스윕의 등록 응답·제어 해시와 다른 개정 또는 중복 접수의 혼용을 거절한다.
#[test]
#[ignore = "TRACEWAVE_S40_COMPARE에 승인된 실제 파생 스윕 사본이 필요합니다."]
fn sweep_is_bound_to_its_original_revision_and_sealed_files() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let project = open_copy("TRACEWAVE_S40_COMPARE", root.path(), "Rust 파생 스윕",
        "550293d592b81cda3bb69e9f15b04106eaed600c2e399999a235984959e40955");
    let id = Uuid::parse_str("aa62f046-fe98-430c-b841-9c16c089c5d4").unwrap();
    let report = check_study(&project, id, "sweep", 1)?;
    assert_eq!(report["receipt"]["input"], "7fe09e60-24f1-4f49-9840-f7d325374974");
    assert_ne!(report["receipt"]["input"], report["head"]);
    assert_eq!(report["receipt"]["review_hash"], "813590fff217eeef7e4f4f4312fab20992c2ca75ca0f18f41a6a7991b505fe4c");
    let reader = project.desktop_request_source();
    drop(project);
    let file = reader.path().join(STATE_FILE);
    let original = fs::read(&file)?;
    let state: Value = serde_json::from_slice(&original)?;
    let key = |status: &str|
    {
        state["study_receipts"].as_object().unwrap().iter()
            .find(|(_, entry)| entry["response"]["state"] == status).unwrap().0.clone()
    };
    let registration = key("ready");
    let control = key("running");
    let damaged = |data: Value| -> Result<()>
    {
        let bytes = serde_json::to_vec(&data)?;
        fs::write(&file, &bytes)?;
        assert!(matches!(reader.lookup_request_id(id), Err(Error::Integrity(_))));
        let query = Query::Key(Uuid::parse_str(&registration).unwrap());
        assert!(matches!(reader.request_report(query), Err(Error::Integrity(_))));
        assert_eq!(fs::read(&file)?, bytes);
        Ok(())
    };
    let mut changed = state.clone();
    changed["study_receipts"][&registration]["response"]["review_hash"] = json!("0".repeat(64));
    damaged(changed)?;
    let mut changed = state.clone();
    changed["study_receipts"][&control]["digest"] = json!("0".repeat(64));
    damaged(changed)?;
    let mut changed = state.clone();
    changed["study_receipts"][&control]["response"]["state"] = json!("resuming");
    damaged(changed)?;
    let mut changed = state.clone();
    changed["study_receipts"][Uuid::new_v4().to_string()] = state["study_receipts"][&registration].clone();
    damaged(changed)?;
    let mut changed = state.clone();
    changed["study_receipts"][Uuid::new_v4().to_string()] = state["study_receipts"][&control].clone();
    damaged(changed)?;
    let mut changed = state.clone();
    changed["design_sweeps"][id.to_string()]["run"]["status"] = json!("ready");
    damaged(changed)?;
    let mut changed = state.clone();
    changed["rf_validation_receipts"][&control] = state["study_receipts"][&control].clone();
    damaged(changed)?;
    let mut changed = state.clone();
    changed["design_sweeps"][id.to_string()]["snapshot"]["revision_id"] = state["head"].clone();
    damaged(changed)?;
    let mut changed = state.clone();
    changed["design_sweeps"][id.to_string()]["snapshot"]["project_id"] = json!(Uuid::new_v4());
    damaged(changed)?;
    fs::write(&file, &original)?;
    let sweep = &state["design_sweeps"][id.to_string()];
    for reference in [&sweep["definition"], &sweep["snapshot"]["artifact"]]
    {
        let path = reader.path().join(reference["uri"].as_str().unwrap());
        let bytes = fs::read(&path)?;
        let mut altered = bytes.clone();
        altered[0] ^= 1;
        fs::write(&path, &altered)?;
        assert!(matches!(reader.lookup_request_id(id), Err(Error::Integrity(_))));
        assert_eq!(fs::read(&path)?, altered);
        let held = path.with_extension("검수대기");
        fs::rename(&path, &held)?;
        assert!(matches!(reader.lookup_request_id(id), Err(Error::MissingArtifact(_))));
        assert!(!path.exists());
        fs::write(&path, &bytes)?;
        assert_eq!(reader.lookup_request_id(id)?, report);
        assert_eq!(fs::read(&file)?, original);
    }
    Ok(())
}

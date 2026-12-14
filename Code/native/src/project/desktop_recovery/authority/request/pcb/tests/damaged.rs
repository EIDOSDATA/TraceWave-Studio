//! @brief 접수 원문과 기록을 독립 사본에서 따로 훼손하고 조회가 고치거나 성공으로 바꾸지 않는지 확인한다.

use super::*;
use crate::project::recorded_fixture::copy_project;

/// @brief 중복 접수·다른 위치·유실된 응답과 다른 명령 키의 충돌을 양쪽 조회 경로에서 모두 거절한다.
#[test]
fn inconsistent_offsets_counts_and_receipts_are_rejected() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let path = root.path().join("접수 원장");
    let (mut project, epoch, id) = partial(&path)?;
    chunk(&mut project, epoch, id, "상면 끝", NAME, 4, &RAW[4..])?;
    let reader = project.desktop_request_source();
    drop(project);
    let file = path.join(STATE_FILE);
    let original: Value = serde_json::from_slice(&fs::read(&file)?)?;
    let key = external_key(epoch, FIRST)?.to_string();
    let upload = id.to_string();
    let check = |state: Value| -> Result<()>
    {
        let bytes = serde_json::to_vec(&state)?;
        fs::write(&file, &bytes)?;
        assert!(matches!(reader.lookup_request_id(id), Err(Error::Integrity(_))));
        assert!(matches!(reader.lookup_request_key(epoch, FIRST), Err(Error::Integrity(_))));
        assert_eq!(fs::read(&file)?, bytes);
        Ok(())
    };
    let mut state = original.clone();
    state["pcb_import_receipts"][Uuid::new_v4().to_string()] = original["pcb_import_receipts"][&key].clone();
    check(state)?;
    let mut state = original.clone();
    state["study_receipts"][&key] = original["pcb_import_receipts"][&key].clone();
    check(state)?;
    let mut state = original.clone();
    state["pcb_import_receipts"][&key]["response"]["received"] = json!(5);
    check(state)?;
    let mut state = original.clone();
    state["pcb_import_receipts"][&key]["response"]["complete"] = json!(true);
    check(state)?;
    let mut state = original.clone();
    state["pcb_import_receipts"][&key]["digest"] = json!("0".repeat(64));
    check(state)?;
    let mut state = original.clone();
    state["pcb_import_receipts"].as_object_mut().unwrap().remove(&external_key(epoch, BEGIN)?.to_string());
    check(state)?;
    let mut state = original.clone();
    state["pcb_imports"][&upload]["files"][0]["received"] = json!(4);
    check(state)?;
    let mut state = original.clone();
    let chunks = &mut state["pcb_imports"][&upload]["files"][0]["chunks"];
    chunks.as_array_mut().unwrap().swap(0, 1);
    check(state)?;
    let mut state = original.clone();
    state["pcb_imports"][&upload]["applied_revision"] = original["head"].clone();
    check(state)?;
    let mut state = original;
    state["pcb_imports"].as_object_mut().unwrap().remove(&upload);
    check(state)?;
    Ok(())
}

/// @brief 각 조각의 해시와 영수증이 맞더라도 완성한 원문이 최초 선언과 다르면 반입을 확정하지 않는다.
#[test]
fn valid_chunks_cannot_override_the_declared_file_digest() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let path = root.path().join("전체 해시 대조");
    let (mut project, epoch, id) = partial(&path)?;
    let mut changed = RAW[4..].to_vec();
    changed[0] ^= 1;
    chunk(&mut project, epoch, id, "다른 상면 끝", NAME, 4, &changed)?;
    chunk(&mut project, epoch, id, "하면", OTHER, 0, BOTTOM)?;
    let file = path.join(STATE_FILE);
    let before = fs::read(&file)?;
    let reader = project.desktop_request_source();
    assert!(matches!(reader.lookup_request_id(id), Err(Error::Integrity(_))));
    assert!(matches!(reader.lookup_request_key(epoch, FIRST), Err(Error::Integrity(_))));
    let hash = digest(&project, "pcb.import.parse", &json!({"upload_id":id}))?;
    assert!(matches!(project.admit_pcb_import_parse(epoch, "분석", hash, id, 103), Err(Error::Integrity(_))));
    assert_eq!(fs::read(file)?, before);
    Ok(())
}

/// @brief 청크의 바이트 한 개가 바뀐 경우와 청크 자체가 사라진 경우를 구분한다.
#[test]
fn missing_and_modified_chunks_stay_untouched() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let path = root.path().join("청크 보존");
    let (project, epoch, id) = partial(&path)?;
    let reader = project.desktop_request_source();
    drop(project);
    let before = fs::read(path.join(STATE_FILE))?;
    let state: Value = serde_json::from_slice(&before)?;
    let chunk = &state["pcb_imports"][id.to_string()]["files"][0]["chunks"][0];
    let file = path.join(chunk["uri"].as_str().unwrap());
    let mut bytes = fs::read(&file)?;
    assert_eq!(bytes, &RAW[..4]);
    bytes[0] ^= 1;
    fs::write(&file, &bytes)?;
    assert!(matches!(reader.lookup_request_id(id), Err(Error::Integrity(_))));
    assert_eq!(fs::read(&file)?, bytes);
    fs::rename(&file, root.path().join("다른 위치"))?;
    assert!(matches!(reader.lookup_request_key(epoch, FIRST), Err(Error::MissingArtifact(_))));
    assert!(!file.exists());
    fs::write(&file, &RAW[..4])?;
    assert_eq!(reader.lookup_request_id(id)?["receipt"]["received"], 4);
    assert_eq!(fs::read(path.join(STATE_FILE))?, before);
    Ok(())
}

/// @brief 동일한 폴더 이름과 전송 내용이어도 요청 해시는 원래 프로젝트에만 유효하다.
#[test]
fn copied_chunks_and_receipts_cannot_change_owner() -> Result<()>
{
    let first = tempfile::tempdir()?;
    let second = tempfile::tempdir()?;
    let path = first.path().join("같은 이름");
    let target = second.path().join("같은 이름");
    let (project, epoch, id) = partial(&path)?;
    let mut document = project.read_revision(project.head())?;
    document["project_id"] = json!(Uuid::new_v4());
    let other = Project::create(&target, &document)?;
    let reader = other.desktop_request_source();
    drop(other);
    copy_project(&path.join("projects"), &target.join("projects"));
    let original: Value = serde_json::from_slice(&fs::read(path.join(STATE_FILE))?)?;
    let file = target.join(STATE_FILE);
    let mut state: Value = serde_json::from_slice(&fs::read(&file)?)?;
    for key in ["pcb_imports", "pcb_import_receipts"]
    {
        state[key] = original[key].clone();
    }
    let bytes = serde_json::to_vec(&state)?;
    fs::write(&file, &bytes)?;
    assert!(matches!(reader.lookup_request_key(epoch, FIRST), Err(Error::Integrity(_))));
    assert!(matches!(reader.lookup_request_id(id), Err(Error::Integrity(_))));
    assert_eq!(fs::read(file)?, bytes);
    Ok(())
}

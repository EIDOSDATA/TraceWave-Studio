//! @brief 보존한 CAM 입력에서 새 묶음을 발행하고 손상 차단은 원래 실패 작업과 구별한다.

use super::*;

/// @brief 이미 종료한 화면 작업의 접수 표시만 닫고 새 제조 작업 하나를 완료까지 실행한다.
fn execute(project: &mut Project, request: DesktopOutputRequest<'_>) -> Result<(Uuid, Value)>
{
    if let Some(previous) = project.desktop_output()?
    {
        assert_eq!(previous["active"], false);
        project.acknowledge_desktop_output(serde_json::from_value(previous["job_id"].clone())?)?;
    }
    let admitted = project.begin_desktop_output(request, None)?;
    let id = serde_json::from_value(admitted["job_id"].clone())?;
    let finished = project.tick_desktop_output(id, None)?.unwrap();
    assert_eq!(finished["active"], false, "{finished}");
    Ok((id, finished))
}

/// @brief 같은 전층 선택으로 별도 발행과 재검수를 실행하고 과거 ZIP·저장 개정이 그대로임을 확인한다.
#[test]
#[ignore = "TRACEWAVE_S50_JOB에 438 정상 승인 프로젝트가 필요합니다."]
fn full_layer_job_publishes_a_new_copy_and_retains_the_old_one() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let mut project = recording(folder.path(), "정상")?;
    let old = Uuid::parse_str(ORIGINAL).unwrap();
    let snapshot = json!({"snapshot_id":"cc37c176-d687-44aa-9491-ad9a332b05ee",
        "content_hash":"64be2a1bc54dfa359a24967a82faf983ce1cc0839aaebf8966c0d85e3c469faf"});
    let options = json!({"layer_ids":["358324a4-f1b0-5295-bb77-b21e2f73a1c5", "6124a63f-c13c-5429-abdd-fcca316edaf0",
        "285e8a77-b42e-5b21-9725-dec828bf19c8"]});
    let review = project.preview_output_pcb(&snapshot, CAM_FORMAT, &options, None)?;
    assert_eq!(review["can_build"], true, "{review}");
    let (job, status) = execute(&mut project, DesktopOutputRequest::Pcb { review: &review })?;
    assert_eq!(status["state"], "completed", "{status}");
    assert_ne!(old, job);
    let item = project.export_get(job)?;
    let manifest = item["manifest_sha256"].as_str().unwrap();
    assert_ne!(manifest, MANIFEST);
    assert_eq!(item["report"]["reader"]["files"], 7);
    assert_eq!(item["report"]["reader"]["holes"], 4);
    assert_eq!(item["report"]["manufacturing_verified"], false);
    assert_eq!(item["report"]["recipient_application_verified"], false);
    let copy = folder.path().join("새 제조 묶음.zip");
    project.desktop_pcb_copy(job, manifest)?.save_to(&copy)?;
    check_members(&project, &item, &fs::read(copy)?)?;
    let (verification, result) = execute(&mut project, DesktopOutputRequest::Verify { job, manifest })?;
    assert_eq!(result["state"], "completed", "{result}");
    let report = project.export_get(verification)?;
    assert_eq!(report["report"]["source_manifest_sha256"], manifest);
    assert_eq!(report["report"]["original_job_id"], json!(job));
    drop(project);
    let reopened = Project::open(&folder.path().join("정상/Project"))?;
    assert_eq!(reopened.saved_revision().to_string(), SAVED);
    assert_eq!(reopened.head(), reopened.saved_revision());
    let previous = folder.path().join("이전 발행.zip");
    reopened.desktop_pcb_copy(old, MANIFEST)?.save_to(&previous)?;
    assert_eq!(sha256(&fs::read(previous)?), "ebb575302644c3f1e8738ef0b2060641edba0f4b67cc40dd1011eb2114efbbef");
    Ok(())
}

/// @brief 임시 사본의 첫 바이트만 바꿔 같은 오류로 ZIP과 재검수를 차단하고 원래 바이트로 회복한다.
#[test]
#[ignore = "TRACEWAVE_S50_JOB에 438 손상 차단 승인 프로젝트가 필요합니다."]
fn damaged_layer_blocks_copy_and_verification_without_publishing_a_report() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let mut project = recording(folder.path(), "손상 차단")?;
    let original = Uuid::parse_str("54dc60cc-4183-4eaa-865e-131b3f443c2f").unwrap();
    let historical = Uuid::parse_str("385d9d1c-7786-4a2e-8715-5bccbfc86185").unwrap();
    let manifest = "5e1268ce994a6dcbc2c0dd8ccbacb84741182bf7d22047fd9c3c14226bf4d74a";
    let prior = project.export_get(historical)?;
    assert_eq!(prior["state"], "failed");
    assert_eq!(prior["error"]["code"], "E_HASH");
    let item = project.export_get(original)?;
    let image = &item["result"]["artifacts"][0];
    let path = project.root.join(image["uri"].as_str().unwrap());
    assert!(path.ends_with("layer-01.gbr"));
    let raw = fs::read(&path)?;
    assert_eq!(sha256(&raw), image["sha256"].as_str().unwrap());
    let mut changed = raw.clone();
    changed[0] ^= 1;
    fs::write(&path, &changed)?;
    let state = fs::read(project.root.join(STATE_FILE))?;
    let target = folder.path().join("손상된 제조 묶음.zip");
    let copy = project.desktop_pcb_copy(original, manifest).and_then(|prepared| prepared.save_to(&target));
    assert!(matches!(copy, Err(Error::Integrity(_))));
    assert!(!target.exists());
    assert_eq!(fs::read(project.root.join(STATE_FILE))?, state);
    let (id, status) = execute(&mut project, DesktopOutputRequest::Verify { job: original, manifest })?;
    assert_ne!(id, historical);
    assert_eq!(status["state"], "failed", "{status}");
    assert_eq!(status["error"]["code"], "E_HASH");
    let failed = project.state.jobs.values().find(|job| job.id == id).unwrap();
    assert!(failed.events.last().unwrap().get("operation_result").is_none_or(Value::is_null));
    assert!(!project.root.join(format!("{}/artifacts/{}", project.api_path()?, failed.run_id)).exists());
    assert_eq!(fs::read(&path)?, changed);
    fs::write(&path, raw)?;
    project.desktop_pcb_copy(original, manifest)?.save_to(&target)?;
    check_members(&project, &item, &fs::read(target)?)?;
    assert_eq!(project.export_get(historical)?, prior);
    assert_eq!(project.saved_revision().to_string(), SAVED);
    assert_eq!(project.head(), project.saved_revision());
    Ok(())
}

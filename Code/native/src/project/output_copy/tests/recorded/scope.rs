//! @brief 같은 스냅샷의 서로 다른 발행과 별도 재검수가 원래 소유한 파일을 검증한다.

use super::*;

/// @brief 과거 재검수가 같은 형상의 새 발행까지 검수한 것으로 취급되지 않게 한다.
#[test]
#[ignore = "TRACEWAVE_S50_JOB에 438 정상 승인 프로젝트가 필요합니다."]
fn cam_recheck_owns_one_report_and_cannot_stand_in_for_another_build() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let project = recording(folder.path(),"정상")?;
    let path = project.root.clone();
    let before = fs::read(path.join(STATE_FILE))?;
    let latest = Uuid::parse_str(ORIGINAL).unwrap();
    let previous = Uuid::parse_str("54dc60cc-4183-4eaa-865e-131b3f443c2f").unwrap();
    let check = Uuid::parse_str("c1c18c5a-f7b0-49d8-84cc-55a871bbce0a").unwrap();
    let current = project.export_get(latest)?;
    let old = project.export_get(previous)?;
    let report = project.export_get(check)?;
    assert_eq!(old["snapshot"],current["snapshot"]);
    assert_eq!(old["snapshot"],report["snapshot"]);
    assert_ne!(old["manifest_sha256"],current["manifest_sha256"]);
    assert_eq!(current["manifest_sha256"],MANIFEST);
    assert_eq!(report["result"]["original_job_id"],json!(previous));
    assert_eq!(report["report"]["source_manifest_sha256"],old["manifest_sha256"]);
    assert_eq!(report["report"]["original_run_id"],old["manifest"]["run_id"]);
    assert_ne!(report["report"]["original_run_id"],current["manifest"]["run_id"]);
    assert_eq!(report["result"]["artifacts"].as_array().unwrap().len(),1);
    assert_eq!(report["result"]["artifacts"][0]["role"],"verification");
    assert!(report["manifest"].is_null());
    for item in [&old,&current,&report]
    {
        assert_eq!(item["report"],item["verification"]);
        assert_eq!(item["report"]["status"],"passed_profile");
        for key in ["recipient_application_verified","manufacturing_verified","physics_verified"]
        {
            assert_eq!(item["report"][key],false);
        }
    }
    let digest = old["manifest_sha256"].as_str().unwrap();
    assert!(matches!(project.desktop_pcb_copy(check,digest),Err(Error::Conflict(_))));
    assert!(matches!(project.desktop_pcb_copy(latest,digest),Err(Error::Integrity(_))));
    assert!(matches!(project.desktop_pcb_copy(previous,MANIFEST),Err(Error::Integrity(_))));
    project.desktop_pcb_copy(latest,MANIFEST)?;
    project.desktop_pcb_copy(previous,digest)?;
    drop(project);
    let reopened = Project::open(&path)?;
    assert_eq!(reopened.export_get(check)?,report);
    assert_eq!(reopened.export_get(latest)?,current);
    assert_eq!(fs::read(path.join(STATE_FILE))?,before);
    Ok(())
}

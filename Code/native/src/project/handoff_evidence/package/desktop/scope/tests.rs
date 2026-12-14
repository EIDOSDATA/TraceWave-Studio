//! @brief 이전 인계의 실제 범위와 손상 거부를 독립 프로젝트에서 확인한다.

use super::*;

/// @brief 두 형식의 발행을 준비한 뒤 프로젝트가 닫혀도 사본에서만 근거와 저장 개정을 확인한다.
#[test]
fn verified_scope_survives_closed_project() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let initial = serde_json::from_slice(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/initial.json")))?;
    let mut project = Project::create(&root.path().join("이전 인계"), &initial)?;
    let revision = project.head();
    let snapshot = project.seal_output_revision(revision, Uuid::new_v4())?;
    let handoff = DesktopPackageKind::Handoff;
    let archive = DesktopPackageKind::Archive;
    let mut copies = Vec::new();
    for (kind, input) in [
        (handoff, json!({
            "snapshot":{"snapshot_id":snapshot["snapshot_id"], "content_hash":snapshot["content_hash"]},
            "records":[], "rights_confirmed":false, "inclusion":"design_and_report"
        })),
        (archive, json!({"expected_revision":revision, "include_sources":false})),
    ]
    {
        let review = project.desktop_package_review(kind, &input)?;
        let receipt = project.publish_desktop_package(kind, &input, review["review_hash"].as_str().unwrap(), Uuid::new_v4())?;
        let id = original_id(&receipt["package_id"])?;
        let hash = receipt["artifact"]["sha256"].as_str().unwrap();
        copies.push((kind, project.desktop_package_copy(kind, id, hash)?));
    }
    drop(project);
    root.close()?;
    for (kind, copy) in copies
    {
        let scope = copy.into_verified_scope(kind)?;
        assert_eq!(scope["revision_id"], json!(revision));
        assert_eq!(scope["profile"], kind.profile());
        assert_eq!(scope["content_hash"], snapshot["content_hash"]);
        if kind == handoff
        {
            assert_eq!(scope["zip_entries"], 5);
            let mut report = json!({"items":scope["items"], "inclusion":"design_and_report", "rights_confirmed":false});
            let item = report["items"].as_array_mut().unwrap().iter_mut().find(|row| row["kind"] == "snapshot").unwrap();
            assert_eq!(item["copy_state"], "included");
            assert_eq!(item["selected_for_copy"], false);
            item["copy_state"] = json!("registered_reference_only");
            assert!(verify_items(&report, &snapshot, "projects/이전 인계", &mut Members::default()).is_err());
        }
        else
        {
            assert_eq!(scope["saved_revision"], json!(revision));
            assert_eq!(scope["revision_count"], 1);
            assert_eq!(scope["snapshot_count"], 1);
            assert!(scope["omitted"].is_array());
        }
    }
    Ok(())
}

/// @brief 불완전한 ZIP을 빈 범위로 표시하지 않는다.
#[test]
fn truncated_zip_has_no_scope()
{
    for kind in [DesktopPackageKind::Handoff, DesktopPackageKind::Archive]
    {
        let copy = PreparedPackageCopy::new(String::new(), b"PK".to_vec(), PathBuf::new());
        assert!(copy.into_verified_scope(kind).is_err());
    }
}

//! @brief 읽기 전용 인계와 독립 편집 복원을 당시 ZIP 및 이전 결과와 대조한다.

use super::{DesktopPackageKind, Project, Uuid, json};
use crate::project::recorded_fixture::open_copy;
use std::fs;
use std::path::PathBuf;

const ENVIRONMENT: &str = "TRACEWAVE_S50_REPORT";

/// @brief 승인된 두 형식만 원래 해시로 독립 저장하고 편집 가능한 쪽의 이전 결과를 다시 연다.
#[test]
#[ignore = "TRACEWAVE_S50_REPORT에 438의 두 승인 ZIP과 게시 프로젝트가 필요합니다."]
fn original_packages_retain_their_own_identity_and_editability()
{
    let root = tempfile::tempdir().unwrap();
    let original = PathBuf::from(std::env::var_os(ENVIRONMENT).unwrap());
    let project = open_copy(ENVIRONMENT, root.path(), "CAD 한글 교환 검증",
        "21c36460552d5242adb582c1dbb36a8f3b828db05033d91c05b0007b98e7b487");
    let before = fs::read(project.root.join("state.json")).unwrap();
    let handoff = DesktopPackageKind::Handoff;
    let archive = DesktopPackageKind::Archive;
    for (kind, wrong, id, name, hash, size) in [
        (handoff, archive, "777987e6-3da2-52aa-b0ff-e037cb1c23f1", "읽기 전용 인계 확인.rfad.zip",
            "e36427b26706ae7766211cd7ac00fca6f2bd38c9f790616e6d9070898e8e3f08", 267_396),
        (archive, handoff, "df82b76b-8148-58c4-927c-cdf0c876a1f0", "편집 복원 인계 확인.rfad.zip",
            "d70617d1bd71b8d03e418a385a1487081bf0cdad53d1a5ee38e5878cf4aac3d6", 317_610),
    ]
    {
        let id = Uuid::parse_str(id).unwrap();
        let path = root.path().join(name);
        assert!(project.desktop_package_copy(wrong, id, hash).is_err());
        assert!(project.desktop_package_copy(kind, id, &"0".repeat(64)).is_err());
        project.desktop_package_copy(kind, id, hash).unwrap().save_to(&path).unwrap();
        assert!(project.desktop_package_copy(kind, id, hash).unwrap().save_to(&path).is_err());
        let bytes = fs::read(&path).unwrap();
        assert_eq!(bytes.len(), size);
        assert_eq!(crate::canonical::sha256(&bytes), hash);
        assert_eq!(fs::read(original.join(name)).unwrap(), bytes);
    }
    let target = root.path().join("독립 편집 사본");
    let readonly = root.path().join("읽기 전용 인계 확인.rfad.zip");
    assert!(crate::review_archive_for_restore(&readonly, &target).is_err());
    let editable = root.path().join("편집 복원 인계 확인.rfad.zip");
    let review = crate::review_archive_for_restore(&editable, &target).unwrap();
    let hash = review["review_hash"].as_str().unwrap();
    assert!(crate::restore_project_archive(&editable, &root.path().join("다른 대상"), hash).is_err());
    crate::restore_project_archive(&editable, &target, hash).unwrap();
    let copy = Project::open(&target).unwrap();
    assert_eq!(copy.saved_revision(), project.saved_revision());
    assert_eq!(copy.revision_ids().count(), 2);
    let source = json!({"kind":"network", "dataset_id":"9cfcdb25-f14b-58be-975c-ca55c1428aba",
        "revision_id":copy.saved_revision(), "snapshot_id":null});
    let pin = copy.describe_result(&source).unwrap()["pin"].clone();
    let exported = copy.export_pinned_result(&source, &pin, "source").unwrap();
    assert_eq!(exported["bytes"], 237_992);
    assert_eq!(exported["sha256"], "89967dfba8b3529c620a15ef9f761e7acd8bd64907e5612ba7277aca8ba9106e");
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), before);
}

/// @brief 같은 CAM 파일의 원 발행과 여러 재검수를 구별해도 선택하지 않은 파일은 묶지 않는다.
#[test]
#[ignore = "TRACEWAVE_S50_REPORT의 제조 검토 사본이 필요합니다."]
fn multiple_inspections_of_one_cam_job_have_distinct_report_lines()
{
    let root = tempfile::tempdir().unwrap();
    let project = open_copy(ENVIRONMENT, root.path(), "Project",
        "43736653c68dc3d41ac0fbfee35912865a3d382b12048054d02822db4353f153");
    let before = fs::read(project.root.join("state.json")).unwrap();
    let request = json!({
        "snapshot":{"snapshot_id":"cc37c176-d687-44aa-9491-ad9a332b05ee",
            "content_hash":"64be2a1bc54dfa359a24967a82faf983ce1cc0839aaebf8966c0d85e3c469faf"},
        "records":[], "rights_confirmed":false, "inclusion":"design_and_report"
    });
    let preview = project.desktop_package_review(DesktopPackageKind::Handoff, &request).unwrap();
    let text = preview["report_markdown"].as_str().unwrap();
    let original = "64b68ff6-c0df-4ea6-864e-c099fa1d584d";
    for id in [
        "d074d9f2-2259-4b14-ba36-e84d612bc399",
        "876adbe5-fa40-4ce5-afbb-d9469b3b00bf",
        "b1b82bc3-ad31-4ba7-a671-f77a9f2960ee",
    ]
    {
        let line = format!("fabrication.gbrjob 재검수 · 작업 {id} · 원 발행 {original}");
        assert_eq!(text.matches(&line).count(), 1, "{text}");
    }
    assert_eq!(preview["evidence_count"], 14);
    assert!(!text.contains("projects/Project/"));
    assert!(!preview["files"].to_string().contains("fabrication.gbrjob"));
    let common = project.handoff_package_preview(&request).unwrap();
    assert_eq!(preview["review_hash"], common["review_hash"]);
    assert_eq!(preview["preview_records"], common["preview_records"]);
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), before);
}

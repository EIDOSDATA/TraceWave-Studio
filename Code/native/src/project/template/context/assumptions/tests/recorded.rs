//! @brief G001 승인 프로젝트와 AN1088 원문을 채택 당시의 봉인 근거로만 확인한다.

use super::*;
use crate::Error;
use crate::project::recorded_fixture::open_copy;
use std::fs;
use std::path::PathBuf;

/// @brief 원문 열기 전 SHA-256 대조가 이뤄지며 검토 중 저장 개정이 바뀌지 않는지 확인한다.
fn verify_pdf(project: &Project, pdf_root: &Path, wrong: &Path) -> Value
{
    let revision = project.saved_revision();
    let document = project.read_revision(revision).unwrap();
    let record = &document["extensions"][ORIGIN_KEY]["instances"][0];
    let id = serde_json::from_value(record["objects"]["geometry"][0]["id"].clone()).unwrap();
    let before = fs::read(project.root.join("state.json")).unwrap();
    let detail = project.desktop_geometry_source(revision, id).unwrap();
    let evidence = &detail["adoption"]["evidence"];
    let name = Path::new(evidence["path"].as_str().unwrap()).file_name().unwrap();
    let original = pdf_root.join(name);
    assert_eq!(project.verify_desktop_geometry_source_pdf(revision, id, &original).unwrap(),
        original.canonicalize().unwrap());
    assert!(matches!(project.verify_desktop_geometry_source_pdf(revision, id, wrong), Err(Error::Integrity(_))));
    assert_eq!(project.desktop_geometry_source(revision, id).unwrap(), detail);
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), before);
    detail
}

/// @brief 실제 초기식의 사용자 가정과 조건, 미검증 범위를 ZIP 복원 뒤에도 세부 출처와 대조한다.
#[test]
#[ignore = "436의 G001 승인 사본과 인쇄 안테나 원문 PDF 폴더가 필요합니다."]
fn recorded_user_assumption_and_original_pdfs_survive_restore()
{
    let folder = tempfile::tempdir().unwrap();
    let source = PathBuf::from(std::env::var_os("TRACEWAVE_UI24_ASSUMPTIONS").unwrap());
    let pdf = PathBuf::from(std::env::var_os("TRACEWAVE_UI24_PDF").unwrap());
    let wrong = source.join("해시가 다른 PDF.pdf");
    let project = open_copy("TRACEWAVE_UI24_ASSUMPTIONS", folder.path(), "Rust 프로젝트",
        "cbd86b42217e7f81505d0ae2b2ba090053d3e5be551630c7cbc5ff195c777dd2");
    let restored = restore(folder.path(), &project);
    let detail = verify_pdf(&restored, &pdf, &wrong);
    assert_eq!(detail["geometry_id"], "48fcbc62-a5c0-54b1-a24e-eec2d46b795e");
    assert_eq!(detail["adoption"]["record_hash"], "679bfa183a253758d0f6a21aeaa8fe89dc45a05bcfe6cebb97c536e3d038817f");
    let estimate = &detail["adoption"]["estimate"];
    let report = restored.project_evidence(restored.saved_revision(), None).unwrap();
    let row = &report["records"][0];
    let source = row["source"].as_str().unwrap();
    let assumptions = row["assumptions"].as_str().unwrap();
    assert!(source.contains("3d096d85e2a57ce999a8f6c489f6b156b66cc03d5f25512ebb59b3465da7ccb5"));
    assert_eq!(estimate["user_assumption"], "문헌 조건에 한정한 시작 길이 대조");
    assert_eq!(estimate["conditions_verified"], false);
    for text in ["채택 당시 조건 확인 · 미검증", "2.45 GHz", "30%", estimate["user_assumption"].as_str().unwrap()]
    {
        assert!(assumptions.contains(text), "{text}");
    }
    for condition in rows(&estimate["recipe"]["conditions"])
    {
        assert!(assumptions.contains(condition.as_str().unwrap()));
    }

    for id in ["G008", "G009"]
    {
        let project = adopt(folder.path(), id);
        let detail = verify_pdf(&project, &pdf, &wrong);
        assert_eq!(detail["adoption"]["evidence"]["geometry_id"], id);
        assert_eq!(detail["adoption"]["evidence"]["sha256"],
            "22ee4e51d53b1c73e1a4e58b4b4d5c23bd5a9c81e2e517faf546d8815a24b536");
    }
}

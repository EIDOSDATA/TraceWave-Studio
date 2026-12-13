//! @brief 439의 STEP 게시 작업과 별도 OCCT 검수 작업을 보존 사본에서 다시 대조한다.

use crate::Project;
use crate::canonical::sha256;
use crate::project::recorded_fixture::open_copy;
use serde_json::{Value, json};
use std::fs;
use uuid::Uuid;

const ORIGINAL: &str = "5c7b0713-2fc2-4084-8316-1aa029a52b79";
const INSPECTION: &str = "f6b183f1-e425-4868-9692-5bd8abadfd67";
const MANIFEST: &str = "30465105d59de64d0e2e4aaf8d8874385f05ae396a3c7e104cab6e34992e4392";

/// @brief 게시한 매니페스트와 등록 산출물을 읽어 완료 이벤트 당시의 요약을 다시 만든다.
fn outcome(project: &Project, id: &str) -> Value
{
    let id = Uuid::parse_str(id).unwrap();
    let job = project.state.jobs.values().find(|job| job.id == id).unwrap();
    let path = project.root.join(project.api_path().unwrap()).join("artifacts")
        .join(job.run_id.to_string()).join("manifest.json");
    let result = project.cad_outcome(job, &path).unwrap();
    assert_eq!(result, job.events.last().unwrap()["operation_result"]);
    assert_eq!(result["body_count"], 5);
    assert_eq!(result["solid_count"], 5);
    assert_eq!(result["kernel_independent"], false);
    assert_eq!(result["physics_verified"], false);
    assert_eq!(result["manufacturing_verified"], false);
    result
}

/// @brief 승인 실행의 원본 AP242와 STEPCAFControl_Reader 검수 보고서의 연결 및 재열기 불변성을 확인한다.
#[test]
#[ignore = "439의 STEP 게시와 별도 재수신 완료 사본이 필요합니다."]
fn approved_ap242_and_inspection_match_the_original_jobs_on_reopen()
{
    let root = tempfile::tempdir().unwrap();
    let project = open_copy("TRACEWAVE_S50_STEP", root.path(), "Rust",
        "f7a87bd00a8ff59f863e0abbc2368b958ed2948f57830eb4495cba2a3d256689");
    let path = project.root.clone();
    let state = fs::read(path.join("state.json")).unwrap();
    let original = Uuid::parse_str(ORIGINAL).unwrap();
    let source = project.step_source(original, MANIFEST).unwrap();
    assert_eq!(source.snapshot["revision_id"], "8d4e444c-c086-46a2-bc88-c07afffbdcd1");
    assert_eq!(source.snapshot["content_hash"], "2ea4c2278b077c592a2fb4ecef0ca8c042f8552aae83708575054c5977ce8b9c");
    assert_eq!(source.files[0].len(), 100068);
    assert_eq!(sha256(&source.files[0]), "101132abc48ab336002c85e478498ca040f19d45ccdcbc087c534a0181232fae");
    assert_eq!(source.binding["step_schema"], "AP242_MANAGED_MODEL_BASED_3D_ENGINEERING_MIM_LF {1 0 10303 442 1 1 4 }");
    assert!(project.step_source(original, &"0".repeat(64)).is_err());
    let posted = outcome(&project, ORIGINAL);
    assert_eq!(posted["artifacts"].as_array().unwrap().len(), 6);
    assert_eq!(posted["environment_placement"].as_array().unwrap().len(), 2);
    let checked = outcome(&project, INSPECTION);
    assert_eq!(checked["artifacts"].as_array().unwrap().len(), 2);
    assert_eq!(checked["source_manifest_sha256"], MANIFEST);
    assert_eq!(checked["original_job_id"], ORIGINAL);
    assert_eq!(checked["verification"]["status"], "passed_same_kernel");
    assert_eq!(checked["verification"]["linear_tolerance_mm"], json!(1e-6));
    let reference = &checked["artifacts"][0];
    let bytes = project.read_artifact_reference(reference, 1024 * 1024).unwrap();
    assert_eq!(sha256(&bytes), "bcc9be56710011c05ee945a2f3b77bbb437150d12c9e61fc0f9a7ec7b4cf8baa");
    let report: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(report["input"], source.binding);
    let bodies = report["verification"]["bodies"].as_array().unwrap();
    for (id, volume) in [("17723a9a-50c3-4fd0-86c2-abb2bc18eed5", 2.25), ("4347a26d-eca0-4117-885a-62d1191eed9e", 240.)]
    {
        let body = bodies.iter().find(|body| body["id"] == id).unwrap();
        assert!((body["volume_mm3"].as_f64().unwrap() - volume).abs() < 1e-9);
    }
    drop(project);

    let reopened = Project::open(&path).unwrap();
    assert_eq!(outcome(&reopened, ORIGINAL), posted);
    assert_eq!(outcome(&reopened, INSPECTION), checked);
    assert_eq!(fs::read(path.join("state.json")).unwrap(), state);
}

/// @brief 별도 검수에서 원 게시의 메시를 다시 읽고 STEP 원문 손상 뒤에는 두 경로 모두 거부한다.
#[test]
#[ignore = "TRACEWAVE_S50_STEP에 439의 게시와 재수신 사본이 필요합니다."]
fn posted_and_inspected_views_require_the_same_intact_ap242()
{
    let root = tempfile::tempdir().unwrap();
    let project = open_copy("TRACEWAVE_S50_STEP", root.path(), "Rust",
        "f7a87bd00a8ff59f863e0abbc2368b958ed2948f57830eb4495cba2a3d256689");
    let state = fs::read(project.root.join("state.json")).unwrap();
    let revision = Uuid::parse_str("8d4e444c-c086-46a2-bc88-c07afffbdcd1").unwrap();
    let snapshot = Uuid::parse_str("7127c1f7-2b06-4b58-a1d5-68d27267065d").unwrap();
    let jobs = [ORIGINAL, INSPECTION].map(|id| Uuid::parse_str(id).unwrap());
    let original = project.desktop_step_mesh(jobs[0], revision, snapshot, MANIFEST).unwrap();
    let inspected = project.desktop_step_mesh(jobs[1], revision, snapshot, MANIFEST).unwrap();
    assert_eq!(original.run_id, inspected.run_id);
    assert_eq!(original.revision_id, revision);
    assert_eq!(original.bodies.len(), 5);
    assert_eq!(original.bodies.iter().map(|body| body.triangles.len()).sum::<usize>(), 732);
    assert_eq!(original.bodies.len(), inspected.bodies.len());
    for (posted, received) in original.bodies.iter().zip(&inspected.bodies)
    {
        assert_eq!(posted.identity, received.identity);
        assert_eq!(posted.vertices, received.vertices);
        assert_eq!(posted.triangles, received.triangles);
    }

    let posted = outcome(&project, ORIGINAL);
    let step = posted["artifacts"].as_array().unwrap().iter().find(|file| file["role"] == "step").unwrap();
    let path = project.root.join(step["uri"].as_str().unwrap()).canonicalize().unwrap();
    assert!(path.starts_with(root.path().canonicalize().unwrap()));
    let mut bytes = fs::read(&path).unwrap();
    bytes[0] ^= 1;
    fs::write(&path, bytes).unwrap();
    for job in jobs
    {
        assert!(project.desktop_step_mesh(job, revision, snapshot, MANIFEST).is_err());
    }
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
}

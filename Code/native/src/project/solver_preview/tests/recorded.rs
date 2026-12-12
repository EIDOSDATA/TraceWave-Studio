//! @brief 436의 두 승인 개정을 원본 해시 확인 후 독립 프로젝트에서 다시 검토한다.

use super::*;
use crate::canonical::sha256;
use std::fs;

/// @brief 사용자 검수 폴더의 개정 문서만 읽고 잠금과 작업 이력은 임시 사본에 한정한다.
fn source(folder: &str, revision: &str, digest: &str) -> Value
{
    let base = PathBuf::from(std::env::var_os("TRACEWAVE_S20_REVIEW").unwrap());
    let file = base.join(folder).join("revisions").join(revision).join("project.json");
    let bytes = fs::read(file).unwrap();
    assert_eq!(sha256(&bytes), digest);
    let document: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(document["revision_id"], revision);
    document
}

/// @brief 승인 조건의 네이티브 계산 결과를 공개 검사와 비교하고 두 읽기에서 작업이 없음을 확인한다.
fn compare(project: &Project, condition: Uuid) -> Value
{
    let revision = project.saved_revision();
    let state = fs::read(project.root.join("state.json")).unwrap();
    let document = project.read_revision(revision).unwrap();
    let records = crate::project::solver_conditions::records(&document);
    let row = records.iter().find(|row| row["id"] == json!(condition)).unwrap();
    let input = json!({"expected_revision":revision,"settings":row["settings"],"include_all_diagnostics":true});
    let desktop = project.desktop_prepare_solver_preview(revision, condition).unwrap().compute();
    let public = project.preview_solver(&input, crate::native_openems().as_deref()).unwrap();
    assert_eq!(desktop["revision_id"], json!(revision));
    for key in ["revision_id", "model", "mesh", "estimated", "blocking_diagnostics", "blocking_total"]
    {
        assert_eq!(desktop[key], public[key], "{key}");
    }
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
    assert!(project.desktop_job_preview(1).is_empty());
    assert_eq!(project.read_revision(revision).unwrap(), document);
    desktop
}

/// @brief 실제 시트와 도체, 17점 조건을 검사하고 별도 명시 준비에서만 세 작업을 게시한다.
#[test]
#[ignore = "436 단일 급전·기록 차단 사본과 네이티브 openEMS 경로가 필요합니다."]
fn recorded_s20_review_and_explicit_preparation()
{
    let root = tempfile::tempdir().unwrap();
    let normal = source("단일 급전", "09a61a73-9027-4c25-afcf-7eff877b43f8",
        "85ca7403c038dda7d19a2d6f594efeab8e9094272799b76926312ebf36143385");
    let path = root.path().join("실행 전 검토");
    let mut project = Project::create(&path, &normal).unwrap();
    let condition = Uuid::parse_str("473fac4b-7d14-4d80-ae94-c2411c45edb4").unwrap();
    let review = compare(&project, condition);
    let model = review["model"]["included"].as_array().unwrap();
    for (role, count) in [("dielectric", 1), ("conductor", 4), ("port", 1)]
    {
        assert_eq!(model.iter().filter(|row| row["role"] == role).count(), count);
    }
    let scope = &review["desktop_scope"];
    assert_eq!(scope["model_report"]["conductor_model"], "conducting_sheet");
    assert_eq!(scope["model_report"]["frequency_hz"].as_array().unwrap().len(), 17);
    assert_eq!(scope["runtime"]["openems_version"], "0.37.0");
    assert_eq!(scope["runtime"]["csxcad_version"], "0.7.0");
    let pad = scope["materials"].as_array().unwrap().iter().find(|row| row["name"] == "패드 개별 동박").unwrap();
    assert_eq!(pad["conductivity"]["value_si"].as_f64(), Some(35000000.0));
    assert!(pad["source_refs"].as_array().unwrap().contains(&json!("독립 PEC 형상")));
    assert_eq!(review["estimated"]["estimated_grid_points"], 282240);
    assert_eq!(review["estimated"]["max_wall_time_seconds"], 240);

    let revision = project.saved_revision();
    let pending = project.begin_desktop_solver_preparation(revision, condition, Uuid::new_v4()).unwrap();
    let ready = project.publish_desktop_solver_preparation(pending.compute().unwrap()).unwrap();
    assert_eq!(ready["revision_id"], json!(revision));
    assert_eq!(ready["condition_id"], json!(condition));
    assert_eq!(ready["sealed_grid"]["lines_sha256"], review["mesh"]["lines_sha256"]);
    assert_eq!(ready["sealed_grid"]["grid_line_counts"], json!([90,64,49]));
    let jobs = project.desktop_job_list();
    assert_eq!(jobs.len(), 3);
    for key in ["snapshot_job", "plan_job", "prepare_job"]
    {
        let job = jobs.iter().find(|row| row["id"] == ready[key]).unwrap();
        assert_eq!(job["state"], "completed");
        assert_eq!(job["revision"], json!(revision));
        assert!(job["solver_run"].is_null());
    }
    drop(project);
    let reopened = Project::open(&path).unwrap();
    assert_eq!(reopened.desktop_job_list(), jobs);
    assert_eq!(reopened.read_revision(revision).unwrap(), normal);

    let mut edited = Project::create(&root.path().join("준비 중 변경"), &normal).unwrap();
    let pending = edited.begin_desktop_solver_preparation(revision, condition, Uuid::new_v4()).unwrap();
    let receipt = edited.apply_desktop_object_name(revision, Uuid::new_v4(), "board",
        Uuid::from_u128(1), "준비 중 개명한 기판").unwrap();
    edited.save(receipt.new_revision).unwrap();
    let snapshots = edited.desktop_job_list();
    assert_eq!(snapshots.len(), 1);
    let calculated = pending.compute().unwrap();
    assert!(matches!(edited.publish_desktop_solver_preparation(calculated), Err(Error::Conflict(_))));
    assert_eq!(edited.desktop_job_list(), snapshots);
    assert_eq!(edited.saved_revision(), receipt.new_revision);
    assert_eq!(edited.read_revision(revision).unwrap(), normal);

    let blocked = source("기록 차단", "3fd6a8f3-28a7-43f3-b883-f36a3da961b8",
        "fd99e72cc6e07560526305d685e3ec2ae6a53cab205182991204ab26bd32dc32");
    let project = Project::create(&root.path().join("차단 입력"), &blocked).unwrap();
    let review = compare(&project, Uuid::parse_str("480e85d3-a451-4660-aaca-91644555cb75").unwrap());
    assert_eq!(review["blocking_total"], 1);
    assert_eq!(review["blocking_diagnostics"][0]["code"], "E_UNSUPPORTED");
    assert_eq!(review["blocking_diagnostics"][0]["details"]["field_path"], "settings.power_balance");
    assert!(review.get("mesh").is_none());
}

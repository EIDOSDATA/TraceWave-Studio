//! @brief 실제 좌표선과 전계 연구의 봉인 격자, 자원 추정치 및 변조 거절을 검증한다.

use super::{Error, Project, Uuid, grid, json};
use crate::canonical::sha256;
use crate::project::{recorded_fixture::copy_project, study::StudyStatus};
use std::fs;
use std::path::PathBuf;

/// @brief 불균일 격자의 모든 좌표를 세고 추정 선 수 불일치와 겹친 선을 거부한다.
#[test]
fn field_grid_checks_the_real_coordinate_lines()
{
    let mut plan = json!({
        "case":{"native":{"mesh_mm":[[-3,0,2],[0,1],[0,0.5,1,4]]}},
        "resource_estimate":{"grid_line_counts":[3,2,4]}
    });
    let (points, hash) = grid(&plan).unwrap();
    assert_eq!(points, 24);
    plan["case"]["native"]["mesh_mm"][0][1] = json!(1);
    assert_ne!(grid(&plan).unwrap().1, hash);
    plan["resource_estimate"]["grid_line_counts"][0] = json!(u64::MAX);
    assert!(matches!(grid(&plan), Err(Error::Integrity(_))));
    plan["resource_estimate"]["grid_line_counts"][0] = json!(3);
    plan["case"]["native"]["mesh_mm"][0][1] = json!(2);
    assert!(matches!(grid(&plan), Err(Error::Integrity(_))));
}

/// @brief 과거 개정의 두 격자 원문을 다시 확인하고 미완료 후보, 중복 및 변조를 독립 사본으로 검증한다.
#[test]
#[ignore = "TRACEWAVE_D21_ADAPTIVE 실제 전계 연구 보존본이 필요합니다."]
fn recorded_field_grid_evidence_follows_sealed_plans()
{
    let base = PathBuf::from(std::env::var_os("TRACEWAVE_D21_ADAPTIVE").unwrap());
    let original = fs::read(base.join("state.json")).unwrap();
    assert_eq!(sha256(&original), "9d9c20feb31ae113df5f34cd52bfbe931c70e3403c4bdc8b11ffe86126ce7192");
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("Rust 실제 실행");
    copy_project(&base, &path);
    let mut project = Project::open(&path).unwrap();
    let id = Uuid::parse_str("7caa5776-6e5b-491a-bf2b-87ae3d76ad76").unwrap();
    let progress = project.desktop_study_progress(id).unwrap();
    let evidence = project.desktop_field_grid_evidence(id).unwrap();
    assert_eq!(evidence, json!({"study_id":id, "cases":[
        {"grid_points":121104, "estimated_memory_bytes":153594368,
         "plan_sha256":"5d4d19dfc376ee28afbdf1aa888e6e7641fb35a779a10dc85b42e26206c41ce7",
         "mesh_sha256":"0aefd8aad79713bb285c99884fcaa7b8112ac2af26eae66403f061dc0b3b894c"},
        {"grid_points":128673, "estimated_memory_bytes":154805408,
         "plan_sha256":"b59fd956ea0da861f17a43420a5b1a233987aca79428322fc7528c29766f14c6",
         "mesh_sha256":"1ac06c4654ad3da3c38ff29c0f7adbd61a9ea41bf387c73908f94d750bca34e6"}
    ]}));
    for index in 0..2
    {
        assert_eq!(evidence["cases"][index]["plan_sha256"], progress["cases"][index]["plan_sha256"]);
    }
    let study = project.state.studies.get_mut(&id).unwrap();
    study.state = StudyStatus::Ready;
    study.assessment = None;
    let candidate = &mut study.cases[1];
    candidate.attempts.clear();
    candidate.result_id = None;
    candidate.sample_evidence = None;
    candidate.prepared_plan = None;
    assert_eq!(project.desktop_field_grid_evidence(id).unwrap(), evidence);
    project.state.studies.get_mut(&id).unwrap().cases[1].estimated_memory_bytes += 1;
    assert!(matches!(project.desktop_field_grid_evidence(id), Err(Error::Integrity(_))));
    let study = project.state.studies.get_mut(&id).unwrap();
    study.cases[1].estimated_memory_bytes -= 1;
    study.cases[1].analysis_plan = study.cases[0].analysis_plan.clone();
    assert!(matches!(project.desktop_field_grid_evidence(id), Err(Error::Integrity(_))));
    drop(project);

    let restored = Project::open(&path).unwrap();
    assert_eq!(restored.desktop_field_grid_evidence(id).unwrap(), evidence);
    assert_eq!(restored.study_sample_comparison(id, 1).unwrap()["rows"].as_array().unwrap().len(), 9);
    let plan = &restored.state.studies[&id].cases[1].analysis_plan["artifact"];
    let file = path.join(plan["uri"].as_str().unwrap()).canonicalize().unwrap();
    assert!(file.starts_with(&restored.root));
    let mut raw = fs::read(&file).unwrap();
    raw[0] ^= 1;
    fs::write(&file, raw).unwrap();
    assert!(matches!(restored.desktop_field_grid_evidence(id), Err(Error::Integrity(_))));
    assert_eq!(fs::read(path.join("state.json")).unwrap(), original);
    assert_eq!(fs::read(base.join("state.json")).unwrap(), original);
}

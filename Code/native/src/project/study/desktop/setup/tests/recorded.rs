//! @brief 444의 승인 개정에서 연구 입력과 후보 세 개의 봉인 및 재전송을 대조한다.

use super::*;
use crate::project::study::desktop::saved_condition;
use crate::project::solver_review_fixture;

/// @brief 세 수준과 각 95초를 보존하고 같은 요청의 재접수에서도 연구와 실제 작업이 늘지 않는다.
#[test]
#[ignore = "444의 저장 조건 사본과 네이티브 openEMS 실행 파일이 필요합니다."]
fn recorded_grid_study_uses_three_levels_and_one_receipt()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("세 수준 고정");
    let (source, condition) = solver_review_fixture::single_port();
    let record = saved_condition(&source, condition).unwrap();
    let mut project = Project::create(&path, &source).unwrap();
    let revision = project.saved_revision();
    let command = Uuid::new_v4();
    let seed = project.desktop_study_seed(revision, condition).unwrap();
    let mut spec = seed["specification"].clone();
    assert_eq!(spec["settings"], record["settings"]);
    spec["name"] = json!("실제 세 수준");
    spec["grid_levels_mm"] = json!([1.2,1.0,0.8]);
    let before = fs::read(path.join("state.json")).unwrap();
    let uniform = project.begin_desktop_study(revision, condition, command, spec.clone(), 95.0).unwrap();
    assert!(matches!(uniform.compute(), Err(Error::Geometry(_))));
    spec["settings"]["air_padding_mm"] = json!(36.0);
    spec["settings"]["mesh_policy"] = json!({"kind":"graded_air","air_cell_mm":2.0,"growth_ratio":1.5});
    let prepare = |timeout: f64|
    {
        project.begin_desktop_study(revision, condition, command, spec.clone(), timeout).unwrap().compute().unwrap()
    };
    let pending = prepare(95.0);
    let repeated = prepare(95.0);
    let changed = prepare(96.0);
    let report = pending.report();
    assert_eq!(report["condition_id"], json!(condition));
    assert_eq!(report["condition_sha256"], canonical_hash(record).unwrap());
    assert_eq!(report["specification_sha256"], canonical_hash(&spec).unwrap());
    assert_eq!(report["distinct_mesh_count"], 3);
    assert_eq!(report["case_timeout_seconds"], 95.0);
    assert_eq!(report["first_pass_timeout_seconds"], 285.0);
    let expected = [([69,53,43],157251), ([71,54,43],164862), ([82,56,43],197456)];
    for (index, (lines, points)) in expected.into_iter().enumerate()
    {
        let level = &report["cases"][index];
        assert_eq!(level["grid_line_counts"], json!(lines));
        assert_eq!(level["grid_points"], points);
        assert_eq!(level["memory_bytes"], 128 * 1024 * 1024 + points * 160);
    }
    assert_eq!(fs::read(path.join("state.json")).unwrap(), before);
    let receipt = project.publish_desktop_study(pending).unwrap();
    let id: Uuid = serde_json::from_value(receipt["study_id"].clone()).unwrap();
    assert_eq!(receipt["state"], "ready");
    assert_eq!(project.saved_revision(), revision);
    assert_eq!(project.history_status().undo_count, 0);
    drop(project);

    let mut project = Project::open(&path).unwrap();
    let saved = fs::read(path.join("state.json")).unwrap();
    assert_eq!(project.publish_desktop_study(repeated).unwrap(), receipt);
    assert!(matches!(project.publish_desktop_study(changed), Err(Error::Conflict(_))));
    assert_eq!(fs::read(path.join("state.json")).unwrap(), saved);
    assert_eq!(project.study_list()["studies"].as_array().unwrap().len(), 1);
    let view = project.study_get(id, None).unwrap();
    assert_eq!(view["specification"], spec);
    assert_eq!(view["snapshot"], receipt["snapshot"]);
    assert_eq!(view["cases"].as_array().unwrap().len(), 3);
    let study = &project.state.studies[&id];
    let definition = project.verify_study_definition(study).unwrap();
    assert_eq!(definition["desktop_input"]["case_timeout_seconds"], 95.0);
    assert_eq!(definition["desktop_input"]["condition_sha256"], canonical_hash(record).unwrap());
    for case in &study.cases
    {
        assert!(case.attempts.is_empty());
        let plan = project.verify_study_case(study, case).unwrap();
        assert_eq!(plan["resource_estimate"]["max_wall_time_seconds"], 95.0);
        assert_eq!(plan["model_report"]["frequency_hz"].as_array().unwrap().len(), 17);
        assert_eq!(plan["case"]["settings"]["timesteps"], record["settings"]["max_timesteps"]);
        assert_eq!(plan["case"]["settings"]["end_criterion"], record["settings"]["end_criterion"]);
    }
    assert!(project.desktop_job_preview(1).is_empty());
    assert_eq!(project.read_revision(revision).unwrap(), source);
    project.state.studies.get_mut(&id).unwrap().name = "다른 연구".to_owned();
    assert!(matches!(project.study_get(id, None), Err(Error::Integrity(_))));
}

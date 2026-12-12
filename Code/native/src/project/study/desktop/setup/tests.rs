//! @brief 격자 연구 조건의 원문 보존과 실제 좌표 및 저장 직전 동시 편집을 검증한다.

mod recorded;

use super::*;
use crate::project::study::{Specification, initial_specification};
use crate::project::study::desktop::DesktopStudyPlan;
use std::fs;
use uuid::Uuid;

/// @brief 과거 S11이 남은 기판 사본에서 편집과 저장을 분리한다.
fn initial() -> Value
{
    serde_json::from_slice(include_bytes!("../../../../../tests/fixtures/initial.json")).unwrap()
}

/// @brief 같은 점 수의 서로 다른 축과 동일한 축을 구별하는 계획이다.
fn candidate(x: f64) -> Value
{
    json!({
        "case":{"native":{"mesh_mm":[[0.0,x,2.0],[0.0,1.0],[0.0,1.0]]}},
        "resource_estimate":{"grid_line_counts":[3,2,2],"cells":2}
    })
}

/// @brief 입력 폭만 감소한 같은 좌표도 검토 대상에 남기고 최초로 같은 실제 격자의 수준을 표시한다.
#[test]
fn identical_coordinates_are_reported_without_rejecting_user_levels()
{
    let plans = [candidate(1.0), candidate(0.9), candidate(1.0)];
    let (rows, distinct) = levels(&plans, &[1.2,1.0,0.8]).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(distinct, 2);
    assert_eq!(rows[0]["grid_points"], rows[1]["grid_points"]);
    assert_ne!(rows[0]["lines_sha256"], rows[1]["lines_sha256"]);
    assert_eq!(rows[0]["lines_sha256"], rows[2]["lines_sha256"]);
    assert!(rows[1].get("same_mesh_as_level").is_none());
    assert_eq!(rows[2]["same_mesh_as_level"], 1);
    assert_eq!(rows[2]["memory_bytes"], 128 * 1024 * 1024 + 12 * 160);
    assert!(matches!(levels(&plans, &[1.2,1.0]), Err(Error::Integrity(_))));
}

/// @brief 직접 지정한 주파수와 종료 조건을 모든 후보에서 유지하고 초안 및 예산 오류를 저장하지 않는다.
#[test]
fn direct_samples_and_limits_are_not_replaced_by_defaults()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("직접 주파수");
    let mut project = Project::create(&path, &initial()).unwrap();
    let condition = Uuid::new_v4();
    let settings = json!({
        "frequency_hz":{"start":2.2e9,"stop":3.8e9,"count":4,"points":[2.2e9,2.4e9,2.9e9,3.8e9]},
        "grid_mm":0.8,"air_padding_mm":36.0,"curve_tolerance_mm":0.025,
        "max_timesteps":12000,"end_criterion":1e-4,
        "mesh_policy":{"kind":"graded_air","air_cell_mm":2.0,"growth_ratio":1.5}
    });
    let created = project.create_desktop_solver_condition(project.head(), condition, "직접 표본", &settings).unwrap();
    project.save(created.new_revision).unwrap();
    drop(project);
    let project = Project::open(&path).unwrap();
    let revision = project.saved_revision();
    let before = fs::read(path.join("state.json")).unwrap();
    let seed = project.desktop_study_seed(revision, condition).unwrap();
    assert_eq!(seed["specification"]["settings"], settings);
    assert_eq!(seed["specification"]["grid_levels_mm"], json!([0.8]));
    let mut specification = seed["specification"].clone();
    specification["grid_levels_mm"] = json!([1.2,1.0,0.8]);
    let inputs = Specification::parse(&specification).unwrap().native_inputs().unwrap();
    assert_eq!(inputs.len(), 3);
    for (input, grid) in inputs.iter().zip([1.2,1.0,0.8])
    {
        assert_eq!(input["auto_mesh"]["grid_mm"], grid);
        assert_eq!(input["auto_mesh"]["mesh_policy"], settings["mesh_policy"]);
        assert_eq!(input["frequency_hz"], settings["frequency_hz"]["points"]);
        assert_eq!(input["timesteps"], settings["max_timesteps"]);
        assert_eq!(input["end_criterion"], settings["end_criterion"]);
    }
    for timeout in [0.0,-1.0,241.0,f64::NAN,f64::INFINITY]
    {
        let result = project.begin_desktop_study(revision, condition, Uuid::new_v4(), specification.clone(), timeout);
        assert!(matches!(result, Err(Error::Resource(_))));
    }
    for levels in [json!([]), json!([1.0,1.0,0.8]), json!([0.6,0.8]), json!([1.2,1.0]),
        json!([1.6,1.5,1.4,1.3,1.2,1.1,0.8])]
    {
        specification["grid_levels_mm"] = levels;
        assert!(matches!(Specification::parse(&specification), Err(Error::Schema(_))));
    }
    assert_eq!(project.desktop_study_seed(revision, condition).unwrap(), seed);
    assert_eq!(fs::read(path.join("state.json")).unwrap(), before);
    assert!(project.desktop_job_preview(1).is_empty());
}

/// @brief 검사 후 저장 직전의 설계 변경은 첫 요청 기간 발급이나 파일 생성 전에 거절한다.
#[test]
fn stale_draft_does_not_issue_a_new_epoch()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("검토와 저장 사이");
    let source = initial();
    let mut project = Project::create(&path, &source).unwrap();
    let revision = project.saved_revision();
    let specification = initial_specification();
    let plans = StudyPlans
    {
        spec: Specification::parse(&specification).unwrap(),
        source: source.clone(),
        snapshot: Value::Null,
        plans: vec![candidate(0.6), candidate(0.5), candidate(0.4)],
        runtime: Value::Null,
        guards: Vec::new(),
    };
    let owner = InputOwner
    {
        project: project.id(),
        root: project.root.clone(),
        revision,
        command: Uuid::new_v4(),
        specification,
        reference: json!({"condition_id":Uuid::new_v4(),"case_timeout_seconds":95.0}),
    };
    let report = report(&owner, &plans, 95.0).unwrap();
    assert_eq!(report["first_pass_timeout_seconds"], 285.0);
    let pending = DesktopStudyPlan { owner, plans, report };
    project.apply_desktop_object_name(revision, Uuid::new_v4(), "board", Uuid::from_u128(1), "새 기판").unwrap();
    assert!(project.state.epoch.is_none());
    let state = fs::read(path.join("state.json")).unwrap();
    assert!(matches!(project.publish_desktop_study(pending), Err(Error::Conflict(_))));
    assert!(project.state.epoch.is_none());
    assert_eq!(fs::read(path.join("state.json")).unwrap(), state);
    assert_eq!(project.study_list()["studies"], json!([]));
    assert_eq!(project.read_revision(revision).unwrap(), source);
}

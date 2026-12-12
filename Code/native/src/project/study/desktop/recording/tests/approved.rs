//! @brief 승인 단일 급전 사본의 실제 계산 격자에서 NF2FF 폐곡면과 위상 중심을 대조한다.

use super::radiation;
use crate::{Error, Project, project::solver_review_fixture};
use serde_json::{Value, json};
use std::fs;
use uuid::Uuid;

/// @brief 검증 문서 444에 기록한 여섯 자리 mm 좌표, 84개 방향 및 흡수층 이격을 확인한다.
fn check_surface(surface: &Value)
{
    assert_eq!(surface["frequency_hz"], json!([3.2e9]));
    assert_eq!(surface["theta_deg"], json!([0,30,60,90,120,150,180]));
    assert_eq!(surface["phi_deg"], json!([0,30,60,90,120,150,180,210,240,270,300,330]));
    assert_eq!(surface["box_clearance_request_mm"], 4.0);
    assert_eq!(surface["phase_center_policy"], "physical_board_center");
    assert_eq!(surface["physics_validated"], false);
    let start = [-4.695652, -4.695652, -4.704783];
    let stop = [34.695652, 14.695652, 5.704783];
    let center = [15.0, 5.0, 0.5];
    for axis in 0..3
    {
        assert!((surface["start_mm"][axis].as_f64().unwrap() - start[axis]).abs() <= 1e-6);
        assert!((surface["stop_mm"][axis].as_f64().unwrap() - stop[axis]).abs() <= 1e-6);
        assert!((surface["center_m"][axis].as_f64().unwrap() * 1000.0 - center[axis]).abs() <= 1e-6);
        for face in 0..2
        {
            assert!(surface["actual_clearance_mm"][axis][face].as_f64().unwrap() >= 4.0);
            assert!(surface["pml_clearance_mm"][axis][face].as_f64().unwrap() > 0.0);
        }
    }
}

/// @brief 실행 요청 없이 실제 설정을 투영하고 흡수층을 넘는 후보는 게시 전에 거부한다.
#[test]
#[ignore = "436 단일 급전 개정과 네이티브 openEMS·nf2ff 설치본이 필요합니다."]
fn approved_radiation_surface_matches_the_recorded_grid()
{
    let folder = tempfile::tempdir().unwrap();
    let (source, id) = solver_review_fixture::single_port();
    let project = Project::create(&folder.path().join("방사 기록 대조"), &source).unwrap();
    let state = fs::read(project.root.join("state.json")).unwrap();
    let revision = project.head();
    let mut draft = project.desktop_study_seed(revision, id).unwrap()["specification"].clone();
    draft["settings"]["radiation"] = radiation();
    let input = project.begin_desktop_study(revision, id, Uuid::new_v4(), draft.clone(), 95.0).unwrap();
    let plan = input.compute().unwrap();
    assert_eq!(plan.report()["cases"][0]["grid_points"], 282240);
    check_surface(&plan.report()["radiation"]);

    draft["settings"]["radiation"]["box_clearance_mm"] = json!(18.0);
    let invalid = project.begin_desktop_study(revision, id, Uuid::new_v4(), draft, 95.0).unwrap();
    assert!(matches!(invalid.compute(), Err(Error::Geometry(_))));
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
    assert_eq!(project.read_revision(revision).unwrap(), source);
    assert!(project.desktop_job_preview(1).is_empty());
    assert_eq!(project.study_list()["studies"], json!([]));
}

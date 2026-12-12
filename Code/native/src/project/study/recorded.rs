//! @brief 수렴 보고서의 원본 실행과 미게시 판정을 독립 사본에서 확인한다.

use super::{Uuid, json};
use crate::project::recorded_fixture::open_copy;
use std::fs;

/// @brief 두 수준의 보고서를 다시 열어 원본이 바뀌지 않고 게시된 판정만 반환하는지 확인한다.
#[test]
#[ignore = "TRACEWAVE_D23_REPORT에 444의 수렴 보고서 보존 사본 두 개가 필요합니다."]
fn published_and_unpublished_reports_preserve_original_evidence()
{
    let root = tempfile::tempdir().unwrap();
    let project = open_copy("TRACEWAVE_D23_REPORT", root.path(), "격자 방사 연구",
        "d24124950df0a36c4a8c6e0ca1e9b0f03d5eff0b63624f1bb6779793da5c8540");
    let id = Uuid::parse_str("6fb10b13-12d7-4363-a620-0ff09393a3b7").unwrap();
    let state = fs::read(project.root.join("state.json")).unwrap();
    let report = project.saved_study_report(id).unwrap();
    let assessment = &report["assessment"];
    assert_eq!(report["assessment_artifact"]["sha256"],
        "9c484d8bc25d0ef3dad373eb95affff77eb519fd138bfa29c445512ae6c4ef9d");
    assert_eq!(assessment["minimum_levels_met"], false);
    assert_eq!(assessment["port_stability"], "not_established");
    assert_eq!(assessment["radiation_mesh_stability"], "not_established");
    assert_eq!(report["specification"]["port_profile"]["minimum_levels"], 3);
    assert_eq!(report["cases"].as_array().unwrap().len(), 2);
    for (index, grid, points, run) in [
        (0, 0.45, 333_540, "393874f0-eda9-43a6-a51b-5002e63d7fdb"),
        (1, 0.40, 371_700, "dc73a065-7fa8-40d9-9b8a-8144bc7da59b"),
    ]
    {
        let row = &report["cases"][index];
        assert_eq!(row["grid_mm"].as_f64(), Some(grid));
        assert_eq!(row["native_grid_points"], points);
        assert_eq!(row["result_id"], run);
        assert_eq!(assessment["case_result_ids"][index], run);
        let source = json!({"kind":"solver", "artifact_id":run});
        let pin = project.describe_result(&source).unwrap()["pin"].clone();
        let history = project.desktop_analysis_conditions(&source, &pin).unwrap();
        assert_eq!(history["input_revision"], report["snapshot"]["revision_id"]);
        assert_eq!(history["input_snapshot"], report["snapshot"]["snapshot_id"]);
        assert_eq!(history["run_id"], run);
        assert_eq!(history["views"]["radiation"], true);
        assert_eq!(project.saved_study_report(id).unwrap(), report);
    }
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
    let path = project.root.join(report["assessment_artifact"]["uri"].as_str().unwrap());
    let mut damaged = fs::read(&path).unwrap();
    damaged[0] ^= 1;
    fs::write(&path, damaged).unwrap();
    assert!(project.saved_study_report(id).is_err());
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);

    let old = open_copy("TRACEWAVE_D23_REPORT", root.path(), "격자 연구",
        "f5486ea861b6601f825cf8ef4896e41085514bab5de9e6d5ca1c9af185e4da11");
    let id = Uuid::parse_str("a7c1b0c6-da93-4d9e-8361-634c9c5185d9").unwrap();
    let state = fs::read(old.root.join("state.json")).unwrap();
    let report = old.saved_study_report(id).unwrap();
    assert_eq!(report["state"], "completed");
    assert_eq!(report["assessment"], json!(null));
    assert_eq!(report["assessment_artifact"], json!(null));
    assert_eq!(fs::read(old.root.join("state.json")).unwrap(), state);
}

//! @brief 과거 실행과 같은 원본에서 등록한 네트워크의 범위 및 핀을 교차 검증한다.

use super::*;
use crate::project::recorded_fixture::open_copy;
use std::fs;

/// @brief 실행 원본만 가진 방사 자료가 등록한 복소 표에 잘못 연결되지 않는지 확인한다.
fn compare(project: &Project, run: &str, dataset: &str, input: &str, count: usize, z0: Value, radiation: bool)
{
    let state = fs::read(project.root.join("state.json")).unwrap();
    let calculation = json!({"kind":"solver", "artifact_id":run});
    let library = json!({
        "kind":"network", "dataset_id":dataset, "revision_id":project.saved_revision(), "snapshot_id":null
    });
    let first = project.describe_result(&calculation).unwrap();
    let second = project.describe_result(&library).unwrap();
    let actual = project.desktop_analysis_conditions(&calculation, &first["pin"]).unwrap();
    let registered = project.desktop_analysis_conditions(&library, &second["pin"]).unwrap();
    assert_eq!(actual["lookup_revision"], input);
    assert_eq!(registered["lookup_revision"], json!(project.saved_revision()));
    assert_ne!(registered["lookup_revision"], input);
    assert_eq!(actual["source_document_role"], "calculation_snapshot");
    assert_eq!(registered["source_document_role"], "library_anchor");
    assert_eq!(actual["views"]["radiation"], radiation);
    assert_eq!(registered["views"]["radiation"], false);
    assert_eq!(actual["input_snapshot"], registered["input_snapshot"]);
    assert!(actual["input_snapshot"].is_string());
    for report in [&actual, &registered]
    {
        assert_eq!(report["input_revision"], input);
        assert_eq!(report["input_matches_current"], false);
        assert_eq!(report["run_id"], run);
        assert_eq!(report["sample_count"], count);
        assert_eq!(report["invalid_value_count"], 0);
        assert_eq!(report["z0_ohm"], z0);
        assert_eq!(report["views"]["field"], false);
        assert_eq!(report["states"]["physics"], "not_established");
        assert_eq!(report["states"]["numerical"], "not_established");
        assert_eq!(report["states"]["manufacturing"], "unknown");
        assert_eq!(report["states"]["measurement"], "unknown");
    }
    assert_eq!(actual["reference_planes"], registered["reference_planes"]);
    assert!(project.desktop_analysis_conditions(&library, &first["pin"]).is_err());
    assert!(project.desktop_analysis_conditions(&calculation, &second["pin"]).is_err());
    let mut changed = second["pin"].clone();
    changed["dataset_sha256"] = json!("0".repeat(64));
    assert!(project.desktop_analysis_conditions(&library, &changed).is_err());
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
}

/// @brief 5점 단일 급전 및 101점 두 포트의 조회 개정과 실제 입력 개정을 구분한다.
#[test]
#[ignore = "436 고급 분석의 원래 저장 사본 두 개가 필요합니다."]
fn registered_networks_keep_their_own_pin_and_original_calculation()
{
    let root = tempfile::tempdir().unwrap();
    let single = open_copy("TRACEWAVE_S30_ADVANCED", root.path(), "고급 분석 화면 검수",
        "c9eae67227c0501c9459a5e4c74c8e1666d8277b51c9b6c5a86fc5e870f49c6e");
    compare(&single, "cbf6e6ef-ad9c-4126-9f68-df341aa482cf", "689343c6-38a4-5aa1-a7a0-950fc36bc848",
        "67689ca2-8688-462d-8b0b-d267364ca20a", 5, json!([[50.0,0.0]]), true);
    let pair = open_copy("TRACEWAVE_S30_ADVANCED", root.path(), "고급 분석 화면 두 포트 검수",
        "c28834da34b414f2dd50e023e3de5c710fe660dfdb94fc0c7ec59f71518e3ee8");
    compare(&pair, "12e00b22-78e8-4b0b-ac1d-feca91953c47", "c3fedd12-5bc9-508b-b728-43781921e3fd",
        "1a3c9963-8fa1-4dd2-b315-f84e17d1fbe1", 101, json!([[50.0,0.0],[75.0,0.0]]), false);
}

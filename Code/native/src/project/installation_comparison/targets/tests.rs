//! @brief 같은 입력의 다른 실행, 변경된 목표 및 손상된 고정 원본을 구별한다.

use super::*;
use crate::project::recorded_fixture::open_copy;
use std::fs;

mod recorded;

/// @brief 현재 설계에 같은 이름만 남았거나 같은 ID의 목표 개정이 달라져도 봉인한 값은 유지한다.
#[test]
fn installation_target_keeps_the_frozen_revision()
{
    let target = json!({"id":"t","revision_id":"one","name":"대역","threshold":-12.});
    for (targets, revision, changed) in [
        (json!([target]), json!("one"), false),
        (json!([{"id":"t","revision_id":"two","name":"대역","threshold":-8.}]), json!("two"), true),
        (json!([{"id":"other","revision_id":"one","name":"대역"}]), Value::Null, true),
    ]
    {
        let row = target_record(&target, &json!({"targets":targets})).unwrap();
        assert_eq!(row["current_target_revision"], revision);
        assert_eq!(row["target_changed"], changed);
        assert_eq!(row["target_original"], target);
        assert_eq!(row["sha256"], canonical_hash(&target).unwrap());
    }
    assert!(target_record(&json!({"id":"t"}), &Value::Null).is_err());
}

/// @brief 같은 기판의 다른 실행은 건너뛰고 같은 실행의 스냅샷 또는 파일 지문 변조는 거부한다.
#[test]
fn installation_projection_requires_the_same_result_and_snapshot()
{
    let operation = json!({"snapshot":{"content_hash":"same"},"normalized_result":{"sha256":"original"}});
    let provenance = json!({"run_id":"a","snapshot":operation["snapshot"],
        "native_solver_projection":{"artifact_id":"a","original_result":operation["normalized_result"]}});
    assert!(matches_run(&provenance, &json!("a"), &operation).unwrap());
    assert!(!matches_run(&provenance, &json!("b"), &operation).unwrap());
    for path in ["/snapshot/content_hash", "/native_solver_projection/original_result/sha256", "/run_id"]
    {
        let mut other = provenance.clone();
        *other.pointer_mut(path).unwrap() = json!("changed");
        assert!(matches!(matches_run(&other, &json!("a"), &operation), Err(Error::Integrity(_))));
    }
}

/// @brief 목표가 없는 원래 격자 두 건에서 현재 설계나 다른 실행의 평가를 대신 붙이지 않는다.
#[test]
#[ignore = "TRACEWAVE_D23_REPORT에 격자 방사 연구 승인 사본이 필요합니다."]
fn approved_installation_targets_preserve_the_unassessed_runs() -> Result<()>
{
    let root = tempfile::tempdir().unwrap();
    let project = open_copy("TRACEWAVE_D23_REPORT", root.path(), "격자 방사 연구",
        "d24124950df0a36c4a8c6e0ca1e9b0f03d5eff0b63624f1bb6779793da5c8540");
    let state = fs::read(project.root.join("state.json"))?;
    let runs = ["393874f0-eda9-43a6-a51b-5002e63d7fdb", "dc73a065-7fa8-40d9-9b8a-8144bc7da59b"];
    let originals = runs.map(|run| project.describe_result(&json!({"kind":"solver","artifact_id":run})).unwrap());
    let mut report = project.compare_installation(&originals)?;
    let empty = json!({"targets":[], "assessments":[]});
    assert_eq!(project.installation_targets(&report, 0)?, empty);
    assert_eq!(project.installation_targets(&report, 1)?, empty);
    assert!(project.installation_targets(&report, 2).is_err());
    report.inputs[0]["pin"] = originals[1]["pin"].clone();
    assert!(project.installation_targets(&report, 0).is_err());
    assert_eq!(project.installation_targets(&report, 1)?, empty);
    assert_eq!(fs::read(project.root.join("state.json"))?, state);
    Ok(())
}

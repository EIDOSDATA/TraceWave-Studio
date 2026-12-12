//! @brief 해석 조건의 첫 저장과 목표·봉인 주파수 재사용을 같은 원본에서 확인한다.

mod historical;
mod linear;
mod mesh;
mod targets;

use crate::Project;
use serde_json::{Value, json};
use uuid::Uuid;

/// @brief 이전 S11 등록 자료와 사용자 편집값이 남은 독립 프로젝트의 원본이다.
fn initial() -> Value
{
    serde_json::from_slice(include_bytes!("../../../tests/fixtures/initial.json")).unwrap()
}

/// @brief 최초 조건과 새 대역을 비교할 수 있도록 격자와 종료 기준을 고정한다.
fn settings(frequency: Value) -> Value
{
    json!({"frequency_hz":frequency,"grid_mm":0.8,"air_padding_mm":18.0,
        "curve_tolerance_mm":0.025,"max_timesteps":12000,"end_criterion":0.0001})
}

/// @brief 네 표본 가운데 세 번째만 다른 목표와 비교할 기준 조건이다.
fn direct() -> Value
{
    json!({"start":2e9,"stop":4e9,"count":4,"points":[2e9,2.8e9,3.4e9,4e9]})
}

/// @brief 최초 저장에 실패해도 조건이나 개정이 남지 않고 재열기 이후 같은 명령은 한 번만 반영된다.
#[test]
fn first_condition_stays_pending_until_saved_and_replays_once()
{
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("첫 조건");
    let mut project = Project::create(&path, &initial()).unwrap();
    let revision = project.head();
    let source = project.read_revision(revision).unwrap();
    let first = settings(json!({"start":2.2e9,"stop":3.8e9,"count":17}));
    let mut invalid = first.clone();
    invalid["air_padding_mm"] = json!(6.0);
    let error = project.create_desktop_solver_condition(revision, Uuid::new_v4(), "등간격 17점", &invalid).unwrap_err();
    assert!(error.to_string().starts_with("E_GEOMETRY"));
    assert!(matches!(error, crate::Error::FieldContext { path:"settings.air_padding_mm", .. }));
    assert_eq!(project.head(), revision);
    assert_eq!(project.history_status().undo_count, 0);

    let command = Uuid::new_v4();
    let receipt = project.create_desktop_solver_condition(revision, command, "등간격 17점", &first).unwrap();
    let next = receipt.new_revision;
    assert_eq!(project.desktop_saved_solver_conditions(revision).unwrap()["saved"], json!([]));
    assert!(project.desktop_saved_solver_conditions(next).is_err());
    project.save(next).unwrap();
    drop(project);

    let mut project = Project::open(&path).unwrap();
    assert_eq!(project.create_desktop_solver_condition(revision, command, "등간격 17점", &first).unwrap(), receipt);
    assert_eq!(project.history_status().undo_count, 1);
    assert_eq!(project.head(), next);
    assert_eq!(project.saved_revision(), next);
    let saved = project.desktop_saved_solver_conditions(next).unwrap();
    assert_eq!(saved["saved"].as_array().unwrap().len(), 1);
    assert_eq!(saved["saved"][0]["id"], json!(command));
    assert_eq!(saved["saved"][0]["revision_id"], json!(revision));
    assert_eq!(saved["saved"][0]["settings"], first);
    let after = project.read_revision(next).unwrap();
    assert_eq!(after["geometry"], source["geometry"]);
    assert_eq!(after["extensions"]["rfad.network-library"], source["extensions"]["rfad.network-library"]);
}

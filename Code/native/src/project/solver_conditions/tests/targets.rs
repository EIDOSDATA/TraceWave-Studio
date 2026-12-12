//! @brief 직접 표본을 포함한 저장 목표의 비교, 차단 및 실제 채택 이력을 검증한다.

use super::{direct, initial, settings};
use crate::project::{NativeCommand, design_edit::apply_design_archive};
use crate::{Error, HistoryRequest, Project, canonical_hash};
use serde_json::{Value, json};
use std::path::Path;
use uuid::Uuid;

/// @brief 편집 명령으로 MHz와 GHz 원문을 저장하고 별도의 직접 4점 조건을 만든다.
fn comparison_source(path: &Path, samples: &[&str]) -> (Project, Uuid, Uuid)
{
    let mut project = Project::create(path, &initial()).unwrap();
    let values = json!({
        "name":"주파수 대조 목표",
        "band.start.mode":"value","band.start.value":"2000","band.start.unit":"MHz",
        "band.end.mode":"value","band.end.value":"4","band.end.unit":"GHz",
        "sampling.kind":"explicit","sampling.explicit":samples
    });
    let created = project.create_desktop_target(project.head(), Uuid::new_v4(), None,
        &values, "명시 표본과 양 끝 주파수 대조").unwrap();
    let target = serde_json::from_value(created["target_id"].clone()).unwrap();
    project.save(project.head()).unwrap();
    let source = Uuid::new_v4();
    let saved = project.create_desktop_solver_condition(project.head(), source, "직접 4점", &settings(direct())).unwrap();
    project.save(saved.new_revision).unwrap();
    (project, source, target)
}

/// @brief 해석기에서 요구하는 양끝 표본이 빠져도 원문을 자동 보충하지 않고 변경안에서 같은 경로를 알려 준다.
#[test]
fn incomplete_explicit_target_is_reported_and_never_silently_extended()
{
    let directory = tempfile::tempdir().unwrap();
    let (mut project, source, target) = comparison_source(&directory.path().join("누락된 양끝"),
        &["2.1 GHz", "2800 MHz", "3.5 GHz", "3900 MHz"]);
    let revision = project.head();
    let history = project.history_status();
    let before = project.read_revision(revision).unwrap();
    let report = project.desktop_solver_target_comparison(revision, source, Some(target)).unwrap();
    assert_eq!(report["candidate"]["points"], json!([2.1e9,2.8e9,3.5e9,3.9e9]));
    assert_eq!(report["blocking"]["code"], "E_SCHEMA");
    assert_eq!(report["blocking"]["details"]["field_path"], "settings.frequency_hz.points");
    let failure = project.apply_desktop_solver_target_band(revision, source, target, Uuid::new_v4(), "양끝 누락").unwrap_err();
    assert!(matches!(failure, Error::FieldContext { path:"settings.frequency_hz.points", .. }));
    assert_eq!(project.head(), revision);
    assert_eq!(project.saved_revision(), revision);
    assert_eq!(project.history_status(), history);
    assert_eq!(project.read_revision(revision).unwrap(), before);
}

/// @brief 변경 명령에서 목표 원문과 개정, 대역 해시, 기준 조건 ID를 검사하고 변경된 출처를 거부한다.
fn check_source(project: &Project, before: &Value, command: Uuid, source: Uuid)
{
    let record = project.edit_receipts().find(|row| row.command_id == command).unwrap();
    let Some(NativeCommand::Design { forward, .. }) = &record.native_command else
    {
        panic!("채택한 목표 대역의 설계 명령이 없습니다.");
    };
    let target = &before["targets"][0];
    assert_eq!(forward["payload"]["target_source"], json!({
        "target_id":target["id"],"target_revision_id":target["revision_id"],
        "target_band_sha256":canonical_hash(&target["band"]).unwrap(),"source_condition_id":source
    }));
    let mut changed = forward.clone();
    changed["payload"]["target_source"]["target_revision_id"] = json!(Uuid::new_v4());
    assert!(matches!(apply_design_archive(before, &changed, &Value::Null), Err(Error::Integrity(_))));
}

/// @brief 저장본을 다시 열어 세 번째 주파수 외의 설정과 원래 목표를 보존하고 취소·재실행을 한 번씩만 적용한다.
#[test]
fn adoption_preserves_sources_and_replays_each_history_operation_once()
{
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("목표 채택");
    let (mut project, source, target) = comparison_source(&path, &["2 GHz", "2800 MHz", "3.5 GHz", "4000 MHz"]);
    let revision = project.head();
    let before = project.read_revision(revision).unwrap();
    let report = project.desktop_solver_target_comparison(revision, source, Some(target)).unwrap();
    assert!(report.get("blocking").is_none());
    assert_eq!(report["target"]["start"]["display_unit"], "MHz");
    assert_eq!(report["target"]["stop"]["display_unit"], "GHz");
    assert_eq!(report["comparison"]["changed_points"], 1);
    assert_eq!(report["comparison"]["first_point_difference"], json!({"position":3,"current":3.4e9,"candidate":3.5e9}));
    let command = Uuid::new_v4();
    let applied = project.apply_desktop_solver_target_band(revision, source, target, command, "세 번째 변경").unwrap();
    let saved = applied.new_revision;
    assert_eq!(project.desktop_saved_solver_conditions(revision).unwrap()["saved"].as_array().unwrap().len(), 1);
    project.save(saved).unwrap();
    drop(project);

    let mut project = Project::open(&path).unwrap();
    assert_eq!(project.apply_desktop_solver_target_band(revision, source, target, command, "세 번째 변경").unwrap(), applied);
    check_source(&project, &before, command, source);
    let adopted = project.read_revision(saved).unwrap();
    assert_eq!(adopted["targets"], before["targets"]);
    let records = super::super::records(&adopted);
    assert_eq!(records.len(), 2);
    assert_eq!(records[0]["settings"], settings(direct()));
    assert_eq!(records[1]["settings"], settings(report["candidate"].clone()));
    let request = |expected_revision| HistoryRequest
    {
        request_key:Uuid::new_v4(), command_id:Uuid::new_v4(), expected_revision
    };
    let undo = request(saved);
    let undone = project.undo(&undo).unwrap();
    assert_eq!(project.undo(&undo).unwrap(), undone);
    assert_eq!(project.read_revision(undone.new_revision).unwrap()["extensions"], before["extensions"]);
    let redo = request(undone.new_revision);
    let restored = project.redo(&redo).unwrap();
    assert_eq!(project.redo(&redo).unwrap(), restored);
    assert_eq!(project.read_revision(restored.new_revision).unwrap()["extensions"], adopted["extensions"]);
    assert_eq!(project.saved_revision(), saved);
}

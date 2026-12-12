//! @brief 방사 초안과 독립 손실 입력을 실행 파일 없이 검사하고 저장 조건과 이력을 보존한다.

mod approved;

use super::validate;
use crate::project::study::Specification;
use crate::{Error, Project};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use uuid::Uuid;

/// @brief 17개 포트 표본 가운데 3.2 GHz를 기록할 폐곡면과 각도 조건이다.
fn radiation() -> Value
{
    json!({"frequency_hz":[3.2e9],"theta_step_deg":30,"phi_step_deg":30,"box_clearance_mm":4.0})
}

/// @brief 설정을 실제 명령으로 만든 뒤 저장·재열기한 독립 프로젝트를 돌려준다.
fn saved(path: &Path, loss: bool) -> (Project, Uuid)
{
    let source: Value = serde_json::from_slice(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/initial.json"))).unwrap();
    let mut project = Project::create(path, &source).unwrap();
    let mut settings = json!({
        "frequency_hz":{"start":2.2e9,"stop":3.8e9,"count":17},"grid_mm":0.8,"air_padding_mm":18.0,
        "curve_tolerance_mm":0.025,"max_timesteps":12000,"end_criterion":0.0001,"radiation":radiation()
    });
    if loss
    {
        settings["power_balance"] = json!({"max_relative_residual":0.03});
    }
    let id = Uuid::new_v4();
    let receipt = project.create_desktop_solver_condition(project.head(), id, "방사 기록", &settings).unwrap();
    project.save(receipt.new_revision).unwrap();
    drop(project);
    (Project::open(path).unwrap(), id)
}

/// @brief 연구 접수 경로가 반환한 오류 코드와 정확한 입력 경로를 함께 확인한다.
fn blocked(project: &Project, id: Uuid, draft: Value, code: &str, expected: &str)
{
    let error = project.begin_desktop_study(project.head(), id, Uuid::new_v4(), draft, 95.0).err().unwrap();
    assert!(error.to_string().starts_with(code), "{error}");
    let Error::FieldContext { path, .. } = error else
    {
        panic!("연구 입력의 원인 필드가 누락됐습니다.");
    };
    assert_eq!(path, expected);
}

/// @brief 중복·역순·대역 이탈과 개수 오류를 구분하고 두 번째와 세 번째 입력으로 연결한다.
#[test]
fn radiation_frequency_errors_identify_the_first_invalid_entry()
{
    let folder = tempfile::tempdir().unwrap();
    let (project, id) = saved(&folder.path().join("주파수"), false);
    let state = fs::read(project.root.join("state.json")).unwrap();
    let draft = project.desktop_study_seed(project.head(), id).unwrap()["specification"].clone();
    for (frequencies, field) in [
        (json!([]), "settings.radiation.frequency_hz"),
        (json!([2.1e9]), "settings.radiation.frequency_hz"),
        (json!([2.2e9,2.2e9]), "settings.radiation.frequency_hz[1]"),
        (json!([2.2e9,null]), "settings.radiation.frequency_hz[1]"),
        (json!([2.2e9,3.2e9,3e9]), "settings.radiation.frequency_hz[2]"),
        (json!([2.2e9,3.2e9,3.9e9]), "settings.radiation.frequency_hz[2]"),
        (json!([2.2e9,2.4e9,3.2e9,3.8e9]), "settings.radiation.frequency_hz")
    ]
    {
        let mut candidate = draft.clone();
        candidate["settings"]["radiation"]["frequency_hz"] = frequencies;
        blocked(&project, id, candidate, "E_SCHEMA", field);
    }
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
}

/// @brief 비어 있는 요청과 꺼진 기록을 구분하고 두 각도와 거리·여섯 경계의 진단을 보존한다.
#[test]
fn invalid_radiation_is_not_silently_dropped_or_deferred_to_the_solver()
{
    let folder = tempfile::tempdir().unwrap();
    let (project, id) = saved(&folder.path().join("폐곡면"), false);
    let draft = project.desktop_study_seed(project.head(), id).unwrap()["specification"].clone();
    let mut candidate = draft.clone();
    candidate["settings"]["radiation"] = Value::Null;
    blocked(&project, id, candidate, "E_SCHEMA", "settings.radiation");
    for (name, value) in [
        ("theta_step_deg", json!(0)), ("phi_step_deg", json!(45)),
        ("box_clearance_mm", json!(0.0)), ("box_clearance_mm", json!(150.1))
    ]
    {
        let mut candidate = draft.clone();
        candidate["settings"]["radiation"][name] = value;
        blocked(&project, id, candidate, "E_RESOURCE", &format!("settings.radiation.{name}"));
    }
    let mut candidate = draft;
    candidate["settings"]["boundary_conditions"] = json!(["PML_8","PML_8","PML_8","PML_8","PML_8","MUR"]);
    blocked(&project, id, candidate, "E_UNSUPPORTED", "settings.boundary_conditions");
    assert!(project.desktop_job_preview(1).is_empty());
}

/// @brief 손실을 해제하면 대역 양끝과 직접 포트 표본 사이의 별도 방사 표본을 모든 후보에 전달한다.
#[test]
fn disabling_unsupported_loss_keeps_the_saved_request_and_candidate_frequencies()
{
    let folder = tempfile::tempdir().unwrap();
    let (project, id) = saved(&folder.path().join("독립 손실"), true);
    let revision = project.saved_revision();
    let state = fs::read(project.root.join("state.json")).unwrap();
    let original = project.desktop_study_seed(revision, id).unwrap();
    let mut draft = original["specification"].clone();
    assert_eq!(draft["settings"]["power_balance"]["max_relative_residual"], 0.03);
    draft["settings"]["power_balance"]["max_relative_residual"] = json!(0.02);
    blocked(&project, id, draft.clone(), "E_UNSUPPORTED", "settings.power_balance");
    draft["settings"].as_object_mut().unwrap().remove("power_balance");
    validate(&draft["settings"]).unwrap();
    assert_eq!(draft["settings"]["radiation"], radiation());
    draft["grid_levels_mm"] = json!([1.2,1.0,0.8]);
    draft["settings"]["radiation"]["frequency_hz"] = json!([2.2e9,3.25e9,3.8e9]);
    validate(&draft["settings"]).unwrap();
    let cases = Specification::parse(&draft).unwrap().native_inputs().unwrap();
    assert_eq!(cases.len(), 3);
    for case in cases
    {
        assert_eq!(case["radiation"], draft["settings"]["radiation"]);
        assert_eq!(case["frequency_hz"].as_array().unwrap().len(), 17);
        assert!(!case["frequency_hz"].as_array().unwrap().contains(&json!(3.25e9)));
        assert!(case.get("power_balance").is_none());
    }
    draft["settings"].as_object_mut().unwrap().remove("radiation");
    validate(&draft["settings"]).unwrap();
    for case in Specification::parse(&draft).unwrap().native_inputs().unwrap()
    {
        assert!(case.get("radiation").is_none());
    }
    assert_eq!(project.desktop_study_seed(revision, id).unwrap(), original);
    assert_eq!(project.head(), revision);
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
}

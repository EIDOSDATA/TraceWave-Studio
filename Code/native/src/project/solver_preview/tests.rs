//! @brief 공개 미리보기와 데스크톱의 차단 판정과 기록 무변경을 대조한다.

mod recorded;
mod project_scope;

use super::*;
use std::fs;

/// @brief 이전 결과 및 미정 입력이 있는 독립 설계 사본을 읽는다.
fn initial() -> Value
{
    serde_json::from_slice(include_bytes!("../../../tests/fixtures/initial.json")).unwrap()
}

/// @brief 2.2~3.8 GHz에서 대역 중앙을 직접 표본으로 포함하는 17점 조건이다.
fn settings() -> Value
{
    json!({
        "frequency_hz":{"start":2.2e9,"stop":3.8e9,"count":17},
        "grid_mm":1.0,"air_padding_mm":20.0,"curve_tolerance_mm":0.05,
        "max_timesteps":12000,"end_criterion":1e-5
    })
}

/// @brief 실행 파일에 접근하기 전에 막히는 입력에서 두 미리보기 경로의 전체 진단을 대조한다.
fn review(project: &Project, settings: Value) -> Value
{
    let revision = project.saved_revision();
    let before = fs::read(project.root.join("state.json")).unwrap();
    let source = project.read_revision(revision).unwrap();
    let executable = project.root.join("실행하지 않는 작업자");
    let input = json!({"expected_revision":revision,"settings":settings,"include_all_diagnostics":true});
    let public = project.preview_solver(&input, Some(&executable)).unwrap();
    let desktop = PreparedSolverPreview
    {
        document: source.clone(),
        snapshot: Value::Null,
        settings,
        executable,
    }.compute();
    assert_eq!(desktop, public);
    assert_eq!(public["revision_id"], json!(revision));
    for field in ["mesh", "model", "estimated", "execution_estimate", "desktop_scope"]
    {
        assert!(public.get(field).is_none());
    }
    assert_eq!(project.saved_revision(), revision);
    assert_eq!(project.head(), revision);
    assert_eq!(project.read_revision(revision).unwrap(), source);
    assert!(project.desktop_job_preview(1).is_empty());
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), before);
    public
}

/// @brief 독립 손실 요청을 같은 경로에서 차단하고 저장한 조건과 과거 결과를 보존한다.
#[test]
fn unsupported_power_balance_is_read_only()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("독립 손실");
    let original = initial();
    let mut project = Project::create(&path, &original).unwrap();
    let first = project.head();
    let mut input = settings();
    input["radiation"] = json!({"frequency_hz":[3.0e9],"theta_step_deg":10,"phi_step_deg":10});
    input["power_balance"] = json!({"max_relative_residual":0.01});
    let condition = project.create_desktop_solver_condition(first, Uuid::new_v4(), "전력 수지", &input).unwrap();
    project.save(condition.new_revision).unwrap();
    drop(project);
    let project = Project::open(&path).unwrap();
    let saved = project.desktop_saved_solver_conditions(condition.new_revision).unwrap();
    let settings = saved["saved"][0]["settings"].clone();
    assert_eq!(settings, input);
    let result = review(&project, settings);
    let first_error = &result["blocking_diagnostics"][0];
    assert_eq!(first_error["code"], "E_UNSUPPORTED");
    assert_eq!(first_error["details"]["field_path"], "settings.power_balance");
    assert_eq!(first_error["field_paths"], json!(["settings.power_balance"]));
    assert_eq!(project.read_revision(first).unwrap(), original);
}

/// @brief 두 개의 실제 제약 위반이 한 코드로 합쳐지거나 첫 위반이 두 번 세어지지 않는다.
#[test]
fn separate_constraint_violations_retain_objects_and_paths()
{
    let root = tempfile::tempdir().unwrap();
    let mut project = Project::create(&root.path().join("동시 위반"), &initial()).unwrap();
    let target = project.create_desktop_target(project.head(), Uuid::new_v4(),
        Some("lorawan-eu868/0.1"), &json!({}), "동시 위반 검사").unwrap();
    let id: Uuid = serde_json::from_value(target["target_id"].clone()).unwrap();
    project.save(project.head()).unwrap();
    let changes = json!({
        "board_width_max.mode":"value","board_width_max.value":"59",
        "board_height_max.mode":"value","board_height_max.value":"39",
        "board_thickness_max.mode":"missing"
    });
    let edit = project.apply_desktop_target_constraints(project.head(), id, Uuid::new_v4(),
        &changes, "기판 치수의 두 한계").unwrap();
    project.save(edit.new_revision).unwrap();
    let source = project.read_revision(edit.new_revision).unwrap();
    let expected = declared_em_diagnostics(&source).unwrap();
    let result = review(&project, settings());
    let rows = result["blocking_diagnostics"].as_array().unwrap();
    assert_eq!(result["blocking_total"], json!(rows.len()));
    let violations = rows.iter().filter(|row| row["code"] == "E_DESIGN_CONSTRAINT").collect::<Vec<_>>();
    assert_eq!(violations, expected.iter().collect::<Vec<_>>());
    for rule in ["board_width_max", "board_height_max"]
    {
        let row = violations.iter().find(|row| row["details"]["rule"] == rule).unwrap();
        assert_eq!(row["entity_ids"], json!([id]));
        assert_eq!(row["field_paths"], json!([format!("targets.{id}.constraints.{rule}")]));
        assert!(row["details"]["id"].is_string());
    }
}

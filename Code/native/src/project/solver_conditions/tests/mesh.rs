//! @brief 국부 격자 편집에서 저장 원본, 대상 식별자와 차단 경로를 확인한다.

mod recorded;

use super::{initial, settings};
use crate::project::solver_conditions::mesh_targets;
use crate::{DesktopGridSettings, Error, Project, canonical_hash, physical_setup};
use serde_json::{Value, json};
use std::fs;
use uuid::Uuid;

/// @brief 저장 조건의 공통 격자를 유지하면서 국부 규칙 목록만 교체한다.
fn grid(rules: &[Value]) -> DesktopGridSettings<'_>
{
    DesktopGridSettings
    {
        grid_mm: 0.5,
        air_padding_mm: 6.0,
        curve_tolerance_mm: 0.025,
        feature_subdivisions: None,
        graded_air: None,
        pec_plane: None,
        boundary_conditions: None,
        local_mesh: Some(rules),
    }
}

/// @brief 대상 원본이 맞지 않는 편집은 입력 위치와 충돌 사유를 함께 돌려준다.
fn assert_conflict(error: Error, path: &str)
{
    let Error::Diagnostic { code, details, .. } = error
    else
    {
        panic!("원본 선택 필드의 진단이 필요합니다.");
    };
    assert_eq!(code, "E_CONFLICT");
    assert_eq!(details["field_path"], path);
}

/// @brief 실제로 존재하는 개구 해시여도 다른 표면층에 연결하거나 제외한 도형을 선택할 수 없다.
#[test]
fn local_mesh_identity_includes_kind_layer_and_opening()
{
    let layer = Uuid::new_v4();
    let other = Uuid::new_v4();
    let via = Uuid::new_v4();
    let opening = json!({"x":{"value_si":0.002},"width":{"value_si":0.001}});
    let second = json!({"x":{"value_si":0.003},"width":{"value_si":0.001}});
    let mut document = json!({
        "geometry":[{"kind":"via","id":via,"name":"검수 비아","include_in_em":false}],
        "ports":[],
        "extensions":{(physical_setup::KEY):{
            "schema":physical_setup::PROFILE,"parts":[],"scenarios":[],"surfaces":[
                {"id":layer,"kind":"solder_mask","name":"위","include_in_em":true,"openings":[opening]},
                {"id":other,"kind":"solder_mask","name":"아래","include_in_em":true,"openings":[second]}
            ]
        }}
    });
    let mut rules = [
        json!({"kind":"via","object_id":via,"priority":40,"max_cell_mm":{"x":0.12}}),
        json!({"kind":"surface_opening","object_id":layer,"priority":60,"max_cell_mm":{"z":0.07},
            "opening_sha256":canonical_hash(&second).unwrap()}),
    ];
    let error = mesh_targets::validate_edits(&document, &Value::Null, &rules).unwrap_err();
    assert_conflict(error, "settings.local_mesh[0].object_id");
    document["geometry"][0]["include_in_em"] = json!(true);
    let error = mesh_targets::validate_edits(&document, &Value::Null, &rules).unwrap_err();
    assert_conflict(error, "settings.local_mesh[1].opening_sha256");
    rules[1]["opening_sha256"] = json!(canonical_hash(&opening).unwrap());
    mesh_targets::validate_edits(&document, &Value::Null, &rules).unwrap();
    rules[0]["kind"] = json!("port");
    let error = mesh_targets::validate_edits(&document, &Value::Null, &rules).unwrap_err();
    assert_conflict(error, "settings.local_mesh[0].object_id");
}

/// @brief 이전 조건을 그대로 읽고 다른 규칙을 추가할 수 있지만 사라진 원본을 새로 적용하지 않는다.
#[test]
fn stale_rule_survives_unrelated_edits_but_cannot_be_reapplied()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("과거 국부 규칙");
    let mut project = Project::create(&path, &initial()).unwrap();
    let old = json!({"kind":"via","object_id":Uuid::new_v4(),"priority":40,"max_cell_mm":{"x":0.12}});
    let mut input = settings(json!({"start":2e9,"stop":4e9,"count":7}));
    input["local_mesh"] = json!([old]);
    let source = Uuid::new_v4();
    let saved = project.create_desktop_solver_condition(project.head(), source, "이전 조건", &input).unwrap();
    let base = saved.new_revision;
    project.save(base).unwrap();
    let state = path.join("state.json");
    let before = fs::read(&state).unwrap();
    let command = Uuid::new_v4();
    let mut changes = [old.clone()];
    changes[0]["priority"] = json!(45);
    let error = project.apply_desktop_solver_grid(base, source, command, "간극 추가", grid(&changes)).unwrap_err();
    assert_conflict(error, "settings.local_mesh[0].object_id");
    assert_eq!(fs::read(&state).unwrap(), before);
    assert_eq!(project.head(), base);
    assert_eq!(project.saved_revision(), base);

    let gap = json!({"kind":"gap","name":"간극","priority":20,"max_cell_mm":{"y":0.1},
        "bounds_mm":[[1,4],[2,5],[0,0.4]]});
    let duplicate = [old.clone(), old.clone()];
    let error = project.apply_desktop_solver_grid(base, source, command, "간극 추가", grid(&duplicate)).unwrap_err();
    assert_conflict(error, "settings.local_mesh[1].object_id");
    assert_eq!(fs::read(&state).unwrap(), before);
    let updated = [gap, old];
    let edit = project.apply_desktop_solver_grid(base, source, command, "간극 추가", grid(&updated)).unwrap();
    project.save(edit.new_revision).unwrap();
    drop(project);
    let project = Project::open(&path).unwrap();
    let report = project.desktop_saved_solver_conditions(edit.new_revision).unwrap();
    assert_eq!(report["saved"][0]["settings"], input);
    assert_eq!(report["saved"][1]["settings"]["local_mesh"], json!(updated));
}

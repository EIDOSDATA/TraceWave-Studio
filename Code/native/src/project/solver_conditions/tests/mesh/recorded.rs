//! @brief 436 검수 사본으로 국부 격자 원본 선택과 미지원 반영역의 읽기 전용 진단을 검증한다.

use super::{assert_conflict, grid};
use crate::Project;
use crate::project::recorded_fixture::open_copy;
use serde_json::{Value, json};
use std::fs;
use uuid::Uuid;

/// @brief 실제 격자를 만들 수 없는 설정이 원래 위치를 표시하고 미리보기와 작업을 남기지 않아야 한다.
fn assert_unsupported(project: &Project, settings: &Value, path: &str)
{
    let revision = project.saved_revision();
    let state = project.root.join("state.json");
    let before = fs::read(&state).unwrap();
    let input = json!({"expected_revision":revision,"settings":settings,"include_all_diagnostics":true});
    let executable = project.root.join("실행하지 않는 작업자");
    let review = project.preview_solver(&input, Some(&executable)).unwrap();
    let diagnostic = &review["blocking_diagnostics"][0];
    assert_eq!(diagnostic["code"], "E_UNSUPPORTED");
    assert_eq!(diagnostic["details"]["field_path"], path);
    assert!(review.get("mesh").is_none());
    assert_eq!(fs::read(&state).unwrap(), before);
}

/// @brief 다른 층의 개구를 잘못 고르면 거부하고 같은 명령으로 올바른 폭을 정정해 원문을 보존한다.
#[test]
#[ignore = "436 비아와 표면층 개구 국부 격자 검수 사본이 필요합니다."]
fn opening_edits_match_both_layer_and_hash_and_preserve_geometry()
{
    let root = tempfile::tempdir().unwrap();
    let mut project = open_copy(
        "TRACEWAVE_D20_MESH", root.path(), "Rust",
        "ab5ba873cc9a35e7607fd4cf52d58fd6b01a7151a05244863d5361ab79ebd904",
    );
    let base = project.saved_revision();
    let original = project.read_revision(base).unwrap();
    let source = Uuid::parse_str("d9f29ba1-3d05-415d-afad-890c4f73fd8a").unwrap();
    let report = project.desktop_saved_solver_conditions(base).unwrap();
    assert_eq!(report, project.solver_conditions(&json!({"expected_revision":base})).unwrap());
    let targets = report["local_mesh_targets"].as_array().unwrap();
    let openings = targets.iter().filter(|row| row["kind"] == "surface_opening").collect::<Vec<_>>();
    assert_eq!(openings.len(), 10);
    assert_eq!(openings[8]["id"], openings[9]["id"]);
    assert_ne!(openings[8]["opening_sha256"], openings[9]["opening_sha256"]);
    let saved = report["saved"].as_array().unwrap();
    let record = saved.iter().find(|row| row["id"] == json!(source)).unwrap();
    let mut settings = record["settings"].clone();
    let mut rules = settings["local_mesh"].as_array().unwrap().clone();
    assert_eq!(rules[0]["kind"], "via");
    assert_eq!(rules[1]["object_id"], openings[9]["id"]);
    assert_eq!(rules[1]["opening_sha256"], openings[9]["opening_sha256"]);
    for rule in &rules
    {
        let mut one = settings.clone();
        one["local_mesh"] = json!([rule]);
        assert_unsupported(&project, &one, "settings.local_mesh");
    }

    let state = project.root.join("state.json");
    let before = fs::read(&state).unwrap();
    let command = Uuid::new_v4();
    rules[1]["object_id"] = openings[0]["id"].clone();
    let error = project.apply_desktop_solver_grid(base, source, command, "개구 폭 정정", grid(&rules)).unwrap_err();
    assert_conflict(error, "settings.local_mesh[1].opening_sha256");
    assert_eq!(fs::read(&state).unwrap(), before);
    assert_eq!(project.head(), base);
    rules[1]["object_id"] = openings[9]["id"].clone();
    rules[1]["max_cell_mm"]["z"] = json!(0.06);
    let receipt = project.apply_desktop_solver_grid(base, source, command, "개구 폭 정정", grid(&rules)).unwrap();
    project.save(receipt.new_revision).unwrap();
    drop(project);
    let project = Project::open(&root.path().join("Rust")).unwrap();
    let updated = project.desktop_saved_solver_conditions(receipt.new_revision).unwrap();
    let added = updated["saved"].as_array().unwrap();
    assert_eq!(&added[..saved.len()], saved.as_slice());
    settings["local_mesh"] = json!(rules);
    assert_eq!(added.last().unwrap()["settings"], settings);
    assert_eq!(updated["local_mesh_targets"], report["local_mesh_targets"]);
    let current = project.read_revision(receipt.new_revision).unwrap();
    assert_eq!(current["geometry"], original["geometry"]);
    assert_eq!(current["ports"], original["ports"]);
    assert_eq!(current["extensions"]["rfad.physical_setup"], original["extensions"]["rfad.physical_setup"]);
    assert_eq!(project.read_revision(base).unwrap(), original);
    assert_unsupported(&project, &settings, "settings.local_mesh");
}

/// @brief 명시 PEC 반영역을 일반 PEC 경계로 바꾸어 계산하지 않고 과거 두 포트 결과를 보존한다.
#[test]
#[ignore = "436 급전 PEC 대칭면 검수 사본이 필요합니다."]
fn symmetry_plane_keeps_the_original_boundary_and_result()
{
    let root = tempfile::tempdir().unwrap();
    let project = open_copy(
        "TRACEWAVE_D20_PEC", root.path(), "두 포트",
        "a3cabe36c305ad4460dbe6e13f534ff9708e941847230e3d92e7fc30a52f1ab2",
    );
    let revision = project.saved_revision();
    let source = project.read_revision(revision).unwrap();
    let artifact = Uuid::parse_str("12e00b22-78e8-4b0b-ac1d-feca91953c47").unwrap();
    let samples = project.solver_samples(artifact).unwrap();
    assert_eq!(samples["samples"].as_array().unwrap().len(), 101);
    let report = project.desktop_saved_solver_conditions(revision).unwrap();
    let saved = report["saved"].as_array().unwrap();
    let condition = saved.iter().find(|row| row["id"] == "a3742c8d-7f1e-42fa-8c2f-04c87647fe7a").unwrap();
    let settings = &condition["settings"];
    assert_eq!(settings["symmetry_plane"], json!({"axis":"y","position_mm":4.75,"wall":"PEC"}));
    assert_eq!(settings["boundary_conditions"], json!(["MUR","MUR","PML_8","PML_8","PML_8","PML_8"]));
    assert_unsupported(&project, settings, "settings.symmetry_plane");
    assert_eq!(project.read_revision(revision).unwrap(), source);
    assert_eq!(project.solver_samples(artifact).unwrap(), samples);
}

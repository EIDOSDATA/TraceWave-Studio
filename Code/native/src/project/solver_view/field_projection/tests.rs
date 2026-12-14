//! @brief 상면 투영의 원본 연결과 입력 개정을 보존 사본에서 대조한다.

use super::*;
use crate::project::recorded_fixture::copy_project;
use std::{fs, path::Path};

/// @brief 다른 실행에서 가져온 모니터, 바꾼 좌표와 범위 밖 단면을 거절한다.
#[test]
fn plane_is_bound_to_the_original_monitor_and_component()
{
    let component = json!({"component":"z","coordinates_mm":{"x":[4.,5.],"y":[6.,7.],"z":[0.75,1.25]}});
    let monitor = json!({"source_ref":{"sha256":"first"},"components":[component]});
    let description = json!({"status":"available","monitors":[monitor]});
    assert_eq!(plane_height(&description, &monitor, &component, 1).unwrap(), 1.25);
    assert!(plane_height(&description, &monitor, &component, 2).is_err());
    let mut moved = component.clone();
    moved["coordinates_mm"]["x"][0] = json!(4.25);
    assert!(plane_height(&description, &monitor, &moved, 0).is_err());
    let mut other = monitor.clone();
    other["source_ref"]["sha256"] = json!("other");
    assert!(plane_height(&description, &other, &component, 0).is_err());
    moved["coordinates_mm"]["x"] = json!([4.25]);
    other["components"] = json!([moved]);
    let thin = json!({"status":"available","monitors":[other]});
    assert!(plane_height(&thin, &other, &moved, 0).is_err());
}

/// @brief 축 반전과 평행 이동을 항등 좌표로 오인하지 않는다.
#[test]
fn frame_chain_requires_the_same_axes_and_origin()
{
    let mut world = json!({"id":"world","parent_frame_id":null,"handedness":"right",
        "translation_si":[0.,0.,0.],"rotation":[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]});
    let mut board = world.clone();
    board["id"] = json!("board");
    board["parent_frame_id"] = json!("world");
    let mut document = json!({"frames":{"world":world,"board":board},"board":{"frame_id":"board"}});
    check_frames(&document).unwrap();
    world["translation_si"][2] = json!(0.001);
    document["frames"]["world"] = world;
    assert!(check_frames(&document).is_err());
    document["frames"]["world"]["translation_si"][2] = json!(0.);
    document["frames"]["board"]["rotation"][0][0] = json!(-1.);
    assert!(check_frames(&document).is_err());
}

/// @brief 빈 상면이나 다른 속성에 연결한 윤곽으로 하부 동박을 대신 표시하지 않는다.
#[test]
fn only_recorded_top_sheets_are_projected_in_millimetres()
{
    let mm = |n: f64| json!({"dimension":"length","value_si":n * 0.001});
    let document = json!({"board":{"id":"pcb","outline":{"kind":"rectangle","width":mm(30.),"height":mm(10.)}},
        "stackup":[{"id":"top","role":"conductor","z_min":mm(1.)}]});
    let polygon = json!([[[2.,4.],[3.,4.],[3.,5.],[2.,5.]]]);
    let native = json!({"properties":[{"model":"conducting_sheet","z_mm":1.,"polygons_mm":polygon}]});
    let mut mapping = json!({"conductor_model":"conducting_sheet","property_sources":[{"property_index":0,
        "layer_id":"top","geometry_id":"g","conducting_sheet":{"sheet_z_mm":1.}}]});
    let view = top_sheets(&document, &native, &mapping).unwrap();
    assert_eq!(view["board_bounds_mm"], json!([[0.,30.],[0.,10.]]));
    assert_eq!(view["sheets"][0]["polygons_mm"], polygon);
    mapping["property_sources"][0]["layer_id"] = json!("bottom");
    assert!(top_sheets(&document, &native, &mapping).is_err());
    mapping["property_sources"][0]["layer_id"] = json!("top");
    mapping["property_sources"][0]["property_index"] = json!(1);
    assert!(top_sheets(&document, &native, &mapping).is_err());
}

/// @brief 승인 원본의 상태 파일을 고정하고 독립 사본의 실행에서만 근거를 읽는다.
fn recorded(path: &Path, hash: &str, run: &str, revision: &str, historical: bool)
{
    let original = fs::read(path.join("state.json")).unwrap();
    assert_eq!(crate::canonical::sha256(&original), hash);
    let root = tempfile::tempdir().unwrap();
    let copy = root.path().join(path.file_name().unwrap());
    copy_project(path, &copy);
    let project = Project::open(&copy).unwrap();
    let state = fs::read(copy.join("state.json")).unwrap();
    let jobs = project.desktop_job_list();
    let source = json!({"kind":"solver","artifact_id":run});
    let detail = project.describe_result(&source).unwrap();
    let pin = &detail["pin"];
    let fields = project.read_pinned_fields(&source, pin, FieldQuery::Describe).unwrap();
    assert_eq!(project.head().to_string() != revision, historical);
    let monitors = fields["monitors"].as_array().unwrap();
    assert_eq!(monitors.len(), if historical { 1 } else { 2 });
    for monitor in monitors
    {
        let component = &monitor["components"][0];
        let view = project.desktop_field_projection(&source, pin, monitor, component, 2, 0).unwrap();
        assert_eq!(view["revision_id"], revision);
        assert_eq!(view["run_id"], run);
        assert_eq!(view["source_ref"], monitor["source_ref"]);
        assert_eq!(view["position_mm"], component["coordinates_mm"]["z"][0]);
        assert_eq!(view["board_bounds_mm"], json!([[0.,30.],[0.,10.]]));
        assert_eq!(view["sheet_z_mm"], 1.);
        let sheets = view["sheets"].as_array().unwrap();
        assert_eq!(sheets.len(), 3);
        assert_eq!(sheets[0]["geometry_id"], "00000000-0000-0000-0000-000000000058");
        assert_eq!(sheets[0]["polygons_mm"][0].as_array().unwrap().len(), 18);
        assert_eq!(sheets[1]["geometry_id"], "00000000-0000-0000-0000-000000000059");
        assert!(project.desktop_field_projection(&source, pin, monitor, component, 1, 0).is_err());
    }
    let monitor = &monitors[0];
    let component = &monitor["components"][0];
    let mut other = pin.clone();
    other["identity_hash"] = json!("changed");
    assert!(project.desktop_field_projection(&source, &other, monitor, component, 2, 0).is_err());
    let projected = project.desktop_field_projection(&source, pin, monitor, component, 2, 0).unwrap();
    for name in ["projection.json", "case.json"]
    {
        let file = copy.join("runs").join(run).join(name);
        let bytes = fs::read(&file).unwrap();
        let mut changed = bytes.clone();
        changed[0] ^= 1;
        fs::write(&file, changed).unwrap();
        assert!(project.desktop_field_projection(&source, pin, monitor, component, 2, 0).is_err());
        fs::write(&file, bytes).unwrap();
        assert_eq!(project.desktop_field_projection(&source, pin, monitor, component, 2, 0).unwrap(), projected);
    }
    assert_eq!(project.desktop_job_list(), jobs);
    assert_eq!(fs::read(copy.join("state.json")).unwrap(), state);
    assert_eq!(fs::read(path.join("state.json")).unwrap(), original);
}

/// @brief 같은 입력 개정의 평면과 체적에서 두 실행별 E와 H의 봉인 참조를 확인한다.
#[test]
#[ignore = "시안 43의 평면과 체적 승인 사본이 필요합니다."]
fn recorded_field_projection_keeps_both_yee_monitors()
{
    let root = std::path::PathBuf::from(std::env::var_os("TRACEWAVE_FIELD_PROJECTION_ROOT").unwrap());
    let revision = "1a3c9963-8fa1-4dd2-b315-f84e17d1fbe1";
    recorded(&root.join("평면/Rust"), "225c56256589a17c07bd7043c98c3843c8bd0aeb49a5d9525a0403f623ecfc69",
        "870e9df4-a25d-4cca-a6c7-9a6600eafafe", revision, false);
    recorded(&root.join("체적/Rust"), "d584c53f614d474a144df7f54eff41fe7c66f63e6fba29a454ad87e53d4c3057",
        "88d8e5d1-be43-48e6-b325-2d66c9415a1f", revision, false);
}

/// @brief 3 GHz 연구의 현재 편집값을 과거 해석의 상면 원문으로 대체하지 않는다.
#[test]
#[ignore = "시안 33의 3 GHz 적응 연구 사본이 필요합니다."]
fn recorded_field_projection_uses_the_calculation_revision()
{
    let path = std::path::PathBuf::from(std::env::var_os("TRACEWAVE_D21_ADAPTIVE").unwrap());
    recorded(&path, "9d9c20feb31ae113df5f34cd52bfbe931c70e3403c4bdc8b11ffe86126ce7192",
        "f7e2c4ac-fae1-4124-84a3-1231c04959e1", "c4befc78-add6-40c9-9688-11877d1d1699", true);
}

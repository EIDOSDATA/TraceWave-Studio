//! @brief Windows 한글 경로의 초기 개정과 실제 저장 및 재사용을 검증한다.

mod ap242;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use tracewave_core::{DesktopRecentProject, DesktopRecentStatus, DesktopRecoveryPreview, Error, HistoryRequest, MoveRequest, Project,
    canonical_bytes, canonical_hash};
use uuid::Uuid;

const FIXTURE: &[u8] = include_bytes!("fixtures/initial.json");

fn fixture() -> Value
{
    serde_json::from_slice(FIXTURE).unwrap()
}

#[test]
#[ignore = "OCCT 작업자와 공개 RC10의 고정 CAD 원본이 필요합니다."]
fn native_occt_board_cutouts()
{
    let worker = std::env::var_os("TRACEWAVE_CAD_WORKER").unwrap();
    let evidence = std::env::var_os("TRACEWAVE_RC10_CAD_EVIDENCE").unwrap();
    let mut doc = read_json(&Path::new(&evidence).join("initial.json"));
    let temporary = tempfile::tempdir().unwrap();
    let quantity = |value_si, dimension, display_unit| serde_json::json!({
        "value_si":value_si,"dimension":dimension,"display_unit":display_unit,
        "status":"user_entered","source_refs":["사용자가 지정한 내부 절삭 치수"],
    });
    let length = |mm| quantity(mm * 0.001, "length", "mm");
    let point = |x, y| [length(x), length(y)];
    let frame = doc["board"]["frame_id"].clone();
    let ids = [Uuid::from_u128(601), Uuid::from_u128(602), Uuid::from_u128(603)];
    let circle = serde_json::json!({"kind":"circle","center":point(18.,28.),"diameter":length(4.)});
    let capsule = serde_json::json!({"kind":"capsule","center":point(30.,33.),"finished_length":length(6.),
        "finished_width":length(2.),"rotation":quantity(std::f64::consts::FRAC_PI_4, "angle", "deg")});
    let polygon = serde_json::json!({"kind":"polygon","outer":[point(42.,24.),point(47.,24.),point(42.,28.)],"holes":[]});
    doc["board"]["cutouts"] = serde_json::json!(ids.iter().zip([circle,capsule,polygon]).map(|(id, shape)| {
        serde_json::json!({"id":id,"frame_id":frame,"shape":shape,"name":"내부 관통 절삭",
            "source_refs":["원본 형상 사용자 입력"],"origin":null,"surface_cut_ids":[]})
    }).collect::<Vec<_>>());
    let project = Project::create(&temporary.path().join("절삭된 기판"), &doc).unwrap();
    let manifest = project.build_cad(Path::new(&worker)).unwrap();
    let validation = read_json(&manifest.with_file_name("validation.json"));
    let expected = 2400.0 - (4.0 * std::f64::consts::PI + 8.0 + std::f64::consts::PI + 10.0);
    let board = &validation["bodies"][0];
    assert_eq!(board["solid_count"], 1);
    assert!((board["volume_mm3"].as_f64().unwrap() - expected).abs() < 1e-8);
    let mesh = project.read_cad_mesh(&manifest).unwrap();
    let substrate = mesh.bodies.iter().find(|body| body.identity.role == "dielectric").unwrap();
    assert!(ids.iter().all(|id| substrate.identity.source_entity_ids.contains(id)));
    assert_eq!(project.read_revision(project.saved_revision()).unwrap(), doc);
    let original = fs::read(&manifest).unwrap();
    for (index, center) in [point(0.5,28.), point(5.,1.), point(30.,33.)].into_iter().enumerate()
    {
        let mut invalid = doc.clone();
        invalid["board"]["cutouts"][0]["shape"]["center"] = serde_json::json!(center);
        let path = temporary.path().join(format!("겹치는 공구 {index}"));
        let project = Project::create(&path, &invalid).unwrap();
        assert!(matches!(project.build_cad(Path::new(&worker)), Err(Error::Geometry(_))));
        assert!(!path.join("projects").exists());
    }
    assert_eq!(fs::read(&manifest).unwrap(), original);
    let hole = Uuid::from_u128(604);
    let mut mechanical = doc.clone();
    mechanical["board"]["cutouts"] = serde_json::json!([{
        "id":ids[0],"frame_id":frame,"name":"도체 관통 절삭",
        "shape":{"kind":"circle","center":point(6.,3.),"diameter":length(0.8)},
        "origin":null,"source_refs":[],"surface_cut_ids":[],
    }]);
    let missing = serde_json::json!({"value_si":null,"dimension":"length","display_unit":"mm","status":"missing","source_refs":[]});
    mechanical["pcb"] = serde_json::json!({"schema":"rfad.pcb/0.1","holes":[{
        "id":hole,"frame_id":frame,"name":"비도금 제조 홀",
        "shape":{"kind":"circle","center":point(6.,1.),"diameter":length(0.3)},
        "span":{"kind":"through_base_stackup"},"tool_diameter":missing,
        "plating":{"state":"unplated","thickness":missing,"material_ref":null,"net_id":null,"pad_ids":[]},
        "origin":null,"source_refs":[],"surface_cut_ids":[],
    }],"footprints":[],"artwork_layers":[],"apertures":[],"keepouts":[],"imports":[]});
    let opened = Project::create(&temporary.path().join("동박 절삭과 제조 홀"),&mechanical).unwrap();
    let manifest = opened.build_cad(Path::new(&worker)).unwrap();
    let mesh = opened.read_cad_mesh(&manifest).unwrap();
    let round = serde_json::from_value::<Uuid>(mechanical["geometry"][0]["id"].clone()).unwrap();
    let split = serde_json::from_value::<Uuid>(mechanical["geometry"][1]["id"].clone()).unwrap();
    let copper = mesh.bodies.iter().find(|body| body.identity.id == round).unwrap();
    assert!(copper.identity.source_entity_ids.contains(&hole));
    let copper = mesh.bodies.iter().find(|body| body.identity.id == split).unwrap();
    assert!(copper.identity.source_entity_ids.contains(&ids[0]));
    let validation = read_json(&manifest.with_file_name("validation.json"));
    let divided = validation["bodies"].as_array().unwrap().iter().find(|row| row["id"] == serde_json::json!(split)).unwrap();
    assert_eq!(divided["solid_count"],2);
    assert_eq!(opened.read_revision(opened.saved_revision()).unwrap(), mechanical);

    let surface = Uuid::from_u128(605);
    mechanical["extensions"]["rfad.physical_setup"] = serde_json::json!({
        "schema":"rfad.physical-setup/0.1","stack":null,"active_scenario_id":null,"parts":[],"scenarios":[],
        "surfaces":[{"id":surface,"name":"윗면 시험 피복","kind":"solder_mask","side":"top","coverage":"board",
            "material_id":null,"offset":length(0.0),"thickness":length(0.03),"x":missing,"y":missing,"width":missing,"height":missing,
            "openings":[],"source_refs":[],"visible":true,"include_in_export":false,"include_in_em":false}],
    });
    mechanical["pcb"]["holes"][0]["surface_cut_ids"] = serde_json::json!([surface]);
    let opened = Project::create(&temporary.path().join("표면 피복과 지정 개구"), &mechanical).unwrap();
    let manifest = opened.build_cad(Path::new(&worker)).unwrap();
    let mesh = opened.read_cad_mesh(&manifest).unwrap();
    let mask = mesh.bodies.iter().find(|body| body.identity.id == surface).unwrap();
    assert_eq!(mask.identity.role,"surface");
    assert!(mask.identity.source_entity_ids.contains(&hole));
    assert!(!mask.identity.source_entity_ids.contains(&ids[0]));
    let checked = read_json(&manifest.with_file_name("validation.json"));
    let measured = checked["bodies"].as_array().unwrap().iter()
        .find(|row| row["id"] == serde_json::json!(surface)).unwrap();
    assert!((measured["volume_mm3"].as_f64().unwrap() - (2400.0 - std::f64::consts::PI * 0.15_f64.powi(2)) * 0.03).abs() < 1e-8);
    assert_eq!(opened.read_revision(opened.saved_revision()).unwrap(),mechanical);

    let scenario = Uuid::from_u128(606);
    let part = Uuid::from_u128(607);
    let setup = &mut mechanical["extensions"]["rfad.physical_setup"];
    setup["active_scenario_id"] = serde_json::json!(scenario);
    setup["scenarios"] = serde_json::json!([{"id":scenario,"name":"설치 상자 검토","source_refs":[]}]);
    setup["parts"] = serde_json::json!([{"id":part,"name":"회전한 외부 상자","scenario_id":scenario,"kind":"box",
        "x":length(66.0),"y":length(7.0),"z":length(-0.4),"width":length(4.0),"height":length(2.0),"depth":length(3.0),
        "yaw":quantity(std::f64::consts::FRAC_PI_2,"angle","deg"),"visible":true,"include_in_export":false,
        "include_in_em":false,"material_id":null,"step":null,"source_refs":[]}]);
    let opened = Project::create(&temporary.path().join("회전한 설치 상자"), &mechanical).unwrap();
    let manifest = opened.build_cad(Path::new(&worker)).unwrap();
    let validation = read_json(&manifest.with_file_name("validation.json"));
    let clearance = &validation["environment_placement"][0];
    assert_eq!(clearance["id"],serde_json::json!(part));
    assert_eq!(clearance["relation"],"separated");
    assert!((clearance["clearance_mm"].as_f64().unwrap() - 4.0).abs() < 1e-6);
    let mesh = opened.read_cad_mesh(&manifest).unwrap();
    let box_ = mesh.bodies.iter().find(|body| body.identity.id == part).unwrap();
    let min_x = box_.vertices.iter().map(|point| point[0]).fold(f64::INFINITY,f64::min);
    assert!((min_x - 64.0).abs() < 1e-6);
    println!("관통 원·슬롯·다각형을 절삭한 유전체 부피 {expected:.12} mm³");
}

#[test]
#[ignore = "OCCT 작업자 실행 파일이 필요합니다."]
fn native_occt_nested_assembly()
{
    let worker = std::env::var_os("TRACEWAVE_CAD_WORKER").unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let folder = temporary.path().join("외부 원본");
    let mut document = fixture();
    let length = |value_si| serde_json::json!({
        "value_si":value_si,"dimension":"length","display_unit":"mm","status":"user_entered","source_refs":[],
    });
    document["stackup"][0]["thickness"] = length(0.000035);
    document["stackup"][0]["z_min"] = length(0.0);
    let project = Project::create(&folder, &document).unwrap();
    let manifest = project.build_cad(Path::new(&worker)).unwrap();
    let external = temporary.path().join("외부 부품.step");
    fs::copy(manifest.with_file_name("model.step"), &external).unwrap();
    let original = fs::read(&external).unwrap();
    let request = temporary.path().join("배치 요청.json");
    let mut specification = serde_json::json!({
        "schema":"tracewave.cad-assembly/0.1", "root_id":"root",
        "parts":[{"id":"part","name":"공유 부품","uri":"외부 부품.step"}],
        "assemblies":[
            {"id":"sub","name":"하위 조립","components":[
                {"name":"왼쪽","definition_id":"part","translation_mm":[0,0,0]},
                {"name":"오른쪽","definition_id":"part","translation_mm":[20,0,0]}
            ]},
            {"id":"root","name":"상위 조립","components":[
                {"name":"브래킷","definition_id":"sub","translation_mm":[0,8,2]}
            ]}
        ]
    });
    let request_bytes = canonical_bytes(&specification).unwrap();
    fs::write(&request, &request_bytes).unwrap();
    let published = project.assemble_cad(Path::new(&worker), &request).unwrap();
    let sealed = fs::read(&published).unwrap();
    let assembly = read_json(&published);
    assert_eq!(assembly["status"], "generated_unverified");
    assert_eq!(assembly["project_id"], serde_json::json!(project.id()));
    assert_eq!(assembly["revision_id"], serde_json::json!(project.saved_revision()));
    assert_eq!(assembly["source_hash"], canonical_hash(&document).unwrap());
    assert_eq!(assembly["original_parts"][0]["source_uri"], "외부 부품.step");
    let output = published.parent().unwrap();
    assert_eq!(fs::read(output.join("request.json")).unwrap(), request_bytes);
    assert_eq!(fs::read(output.join("originals/0.step")).unwrap(), original);
    let validation = read_json(&output.join("assembly-validation.json"));
    assert_eq!(validation["status"], "passed_same_kernel");
    assert_eq!(validation["shared_definition_count"], 1);
    assert_eq!(validation["placement_count"], 2);
    let placements = validation["placements"].as_array().unwrap();
    assert_eq!(placements[0]["path"], "상위 조립/브래킷/오른쪽");
    assert_eq!(placements[1]["path"], "상위 조립/브래킷/왼쪽");
    assert_eq!(placements[0]["translation_mm"], serde_json::json!([20.0,8.0,2.0]));
    assert_eq!(placements[1]["translation_mm"], serde_json::json!([0.0,8.0,2.0]));
    for placement in placements
    {
        assert_eq!(placement["definition"], "공유 부품");
        assert_eq!(placement["solid_count"], 1);
        assert!(placement["volume_mm3"].as_f64().is_some_and(|volume| volume > 0.));
    }
    let mut source_step = fs::read_to_string(output.join("assembly.step")).unwrap();
    for name in ["상위 조립", "하위 조립", "브래킷", "왼쪽", "오른쪽", "공유 부품"]
    {
        let hex = name.encode_utf16().map(|unit| format!("{unit:04X}")).collect::<String>();
        source_step = source_step.replace(name, &format!("\\X2\\{hex}\\X0\\"));
    }
    assert!(source_step.is_ascii());
    let digest = format!("{:x}", Sha256::digest(source_step.as_bytes()));
    let chunks = STANDARD.encode(source_step).as_bytes().chunks(4096)
        .map(|chunk| std::str::from_utf8(chunk).unwrap().to_owned()).collect::<Vec<_>>();
    let scenario = Uuid::from_u128(601);
    let part = Uuid::from_u128(602);
    let missing = json!({"value_si":null,"dimension":"length","display_unit":"mm","status":"missing","source_refs":[]});
    document["extensions"]["rfad.physical_setup"] = json!({
        "schema":"rfad.physical-setup/0.1","stack":null,"surfaces":[],"active_scenario_id":scenario,
        "scenarios":[{"id":scenario,"name":"외부 조립 검토","source_refs":[]}],
        "parts":[{"id":part,"name":"봉인된 외부 조립","scenario_id":scenario,"kind":"step",
            "x":length(0.075),"y":length(0.005),"z":length(0.006),"width":missing,"height":missing,"depth":missing,
            "yaw":{"value_si":std::f64::consts::FRAC_PI_2,"dimension":"angle","display_unit":"deg",
                "status":"user_entered","source_refs":[]},
            "visible":true,"include_in_export":true,"include_in_em":false,"material_id":null,"source_refs":[],
            "step":{"name":"현재 파일 경로가 없는 조립.step","sha256":digest,"chunks":chunks}}],
    });
    let installed = Project::create(&temporary.path().join("저장 개정의 외부 조립"), &document).unwrap();
    let placement = installed.build_cad(Path::new(&worker)).unwrap();
    let report = read_json(&placement.with_file_name("validation.json"));
    let source = &report["environment_sources"][0];
    assert_eq!(source["sha256"], digest);
    assert_eq!(source["hierarchy_in_step"], true);
    let tree = &source["assembly"];
    assert_eq!(tree["original_root_name"], "상위 조립");
    assert_eq!(tree["shared_definition_count"], 1);
    assert_eq!(tree["placement_count"], 2);
    for (index, (suffix, position)) in [("오른쪽", [67., 25., 8.]), ("왼쪽", [67., 5., 8.])].into_iter().enumerate()
    {
        let occurrence = &tree["placements"][index];
        assert_eq!(occurrence["path"], format!("{part}/브래킷/{suffix}"));
        assert_eq!(occurrence["definition"], "공유 부품");
        assert!(occurrence["translation_mm"].as_array().unwrap().iter().zip(position)
            .all(|(actual, expected)| (actual.as_f64().unwrap() - expected).abs() < 1e-7));
    }
    assert_eq!(installed.read_revision(installed.saved_revision()).unwrap(), document);

    document["extensions"]["rfad.physical_setup"]["parts"][0]["instance_offsets"] = json!([
        {"path":[1,1,1],"translation_mm":[2.0,-1.0,3.0],"rotation_deg":[0.0,0.0,90.0]},
        {"path":[1,1,2],"target_origin_mm":[60.0,40.0,11.0],"rotation_deg":[0.0,90.0,0.0]},
    ]);
    let updated = Project::create(&temporary.path().join("저장 개정의 말단별 배치"), &document).unwrap();
    let placement = updated.build_cad(Path::new(&worker)).unwrap();
    let report = read_json(&placement.with_file_name("validation.json"));
    let source = &report["environment_sources"][0];
    assert_eq!(source["sha256"], digest);
    assert_eq!(source["instance_offsets"], document["extensions"]["rfad.physical_setup"]["parts"][0]["instance_offsets"]);
    let tree = &source["assembly"];
    assert_eq!(tree["shared_definition_count"], 1);
    for (index, position) in [[60., 40., 11.], [68., 7., 11.]].into_iter().enumerate()
    {
        assert!(tree["placements"][index]["translation_mm"].as_array().unwrap().iter().zip(position)
            .all(|(actual, expected)| (actual.as_f64().unwrap() - expected).abs() < 1e-7));
    }

    assert_eq!(fs::read(&external).unwrap(), original);
    specification["parts"][0]["uri"] = serde_json::json!("../외부 부품.step");
    fs::write(&request, canonical_bytes(&specification).unwrap()).unwrap();
    assert!(matches!(project.assemble_cad(Path::new(&worker), &request), Err(Error::Schema(_))));
    specification["parts"][0]["uri"] = serde_json::json!("외부 부품.step");
    specification["root_id"] = serde_json::json!("sub");
    fs::write(&request, canonical_bytes(&specification).unwrap()).unwrap();
    assert!(matches!(project.assemble_cad(Path::new(&worker), &request), Err(Error::Geometry(_))));
    assert_eq!(fs::read_dir(output.parent().unwrap()).unwrap().count(), 2);
    assert_eq!(fs::read(&published).unwrap(), sealed);
    println!("{validation}");
}

fn test_move(project: &Project) -> MoveRequest
{
    MoveRequest {
        request_key: Uuid::new_v4(),
        command_id: Uuid::new_v4(),
        expected_revision: project.head(),
        geometry_id: Uuid::from_u128(3),
        dx_mm: 1.0,
        dy_mm: 0.0,
    }
}

fn coordinates(document: &Value) -> [f64; 4]
{
    let line = &document["geometry"][0];
    [
        line["start"][0]["value_si"].as_f64().unwrap(),
        line["start"][1]["value_si"].as_f64().unwrap(),
        line["end"][0]["value_si"].as_f64().unwrap(),
        line["end"][1]["value_si"].as_f64().unwrap(),
    ]
}

#[test]
fn initial_revision()
{
    let initial = fixture();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("도체 이동 초기 설계");
    let project = Project::create(&path, &initial).unwrap();
    let first = project.head();
    assert_eq!(project.saved_revision(), first);
    assert_eq!(coordinates(&initial), [0.001, 0.002, 0.01, 0.002]);
    assert_eq!(initial["geometry"][0]["start"][0]["display_unit"], "mm");
    let drawing = project.board_drawing(first).unwrap();
    assert_eq!(drawing.outline_mm[2], [60.0, 40.0]);
    assert_eq!(drawing.conductors[0].id, Uuid::from_u128(3));
    assert_eq!(drawing.conductors[0].start_mm, [1.0, 2.0]);
    assert_eq!(drawing.conductors[0].end_mm, [10.0, 2.0]);
    assert_eq!(canonical_bytes(&initial).unwrap(), FIXTURE);
    assert_eq!(project.revision(first).unwrap().sha256, "fc600f2d0ece3ef7481d61d7e9fbcb3736e4a26e18ad879c97d643b176c38276");
    assert!(matches!(Project::open(&path), Err(Error::Conflict(_))));
    assert!(matches!(Project::create(&path, &initial), Err(Error::Conflict(_))));
    drop(project);
    let project = Project::open(&path).unwrap();
    assert_eq!(project.read_revision(first).unwrap(), initial);
}

#[test]
fn display_length_preference_does_not_change_translation()
{
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("표시 단위 편집");
    let mut original = fixture();
    let extension = "rfad.desktop-view";
    original["extensions"][extension] = json!({"schema":"rfad.desktop-view/0.1","length_display_unit":"um"});
    let mut project = Project::create(&path, &original).unwrap();
    let before = project.head();
    let request = test_move(&project);
    let receipt = project.move_conductor(&request).unwrap();
    project.save(receipt.new_revision).unwrap();
    drop(project);

    let mut reopened = Project::open(&path).unwrap();
    let moved = reopened.read_revision(receipt.new_revision).unwrap();
    assert_eq!(reopened.read_revision(before).unwrap(), original);
    assert_eq!(moved["extensions"], original["extensions"]);
    assert_eq!(moved["geometry"][0]["start"][0]["value_si"], 0.002);
    assert_eq!(moved["geometry"][0]["width"], original["geometry"][0]["width"]);
    assert_eq!(reopened.move_conductor(&request).unwrap(), receipt);

    original["extensions"][extension]["unknown_ref"] = json!(request.geometry_id);
    let mut unknown = Project::create(&folder.path().join("미지 표시 확장"), &original).unwrap();
    let request = test_move(&unknown);
    assert!(matches!(unknown.move_conductor(&request), Err(Error::Unsupported(_))));
}

#[test]
fn move_save_reopen_and_replay()
{
    let initial = fixture();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("도체 이동 재열기");
    let mut project = Project::create(&path, &initial).unwrap();
    let request = test_move(&project);
    let receipt = project.move_conductor(&request).unwrap();
    assert_eq!(project.saved_revision(), request.expected_revision);
    assert_eq!(project.save(receipt.new_revision).unwrap().id, receipt.new_revision);
    drop(project);

    let mut project = Project::open(&path).unwrap();
    let saved = project.read_revision(project.saved_revision()).unwrap();
    assert_eq!(saved["parent_revision_ids"], serde_json::json!([request.expected_revision]));
    assert_eq!(coordinates(&saved), [0.002, 0.002, 0.011, 0.002]);
    assert_eq!(
        saved["geometry"][0]["start"][0]["source_refs"],
        initial["geometry"][0]["start"][0]["source_refs"]
    );
    let state = fs::read(path.join("state.json")).unwrap();
    assert_eq!(project.move_conductor(&request).unwrap(), receipt);
    assert_eq!(project.head(), receipt.new_revision);
    assert_eq!(project.saved_revision(), receipt.new_revision);
    assert_eq!(project.read_revision(request.expected_revision).unwrap(), initial);

    let changed_payload = MoveRequest { dx_mm: 2.0, ..request.clone() };
    assert!(matches!(project.move_conductor(&changed_payload), Err(Error::IdempotencyConflict(_))));
    let stale = MoveRequest { request_key: Uuid::new_v4(), ..request };
    assert!(matches!(project.move_conductor(&stale), Err(Error::Conflict(_))));
    assert_eq!(fs::read(path.join("state.json")).unwrap(), state);
    assert_eq!(fs::read_dir(path.join("revisions")).unwrap().count(), 2);
}

fn read_json(path: &Path) -> Value
{
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn history_request(project: &Project) -> HistoryRequest
{
    HistoryRequest {
        request_key: Uuid::new_v4(),
        command_id: Uuid::new_v4(),
        expected_revision: project.head(),
    }
}

#[test]
fn history_survives_reopen_and_previous_store_layout()
{
    let original = fixture();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("이전 저장 구조");
    let mut project = Project::create(&path, &original).unwrap();
    let initial = project.head();
    let adjusted = project.move_conductor(&test_move(&project)).unwrap();
    project.save(adjusted.new_revision).unwrap();
    drop(project);

    let state_path = path.join("state.json");
    let mut state = read_json(&state_path);
    state.as_object_mut().unwrap().remove("history");
    fs::write(&state_path, serde_json::to_vec(&state).unwrap()).unwrap();
    let raw = fs::read(&state_path).unwrap();
    let mut project = Project::open(&path).unwrap();
    assert_eq!(fs::read(&state_path).unwrap(), raw);
    assert_eq!(project.history_status().undo_count, 1);
    let request = history_request(&project);
    let undo = project.undo(&request).unwrap();
    assert_eq!(project.saved_revision(), adjusted.new_revision);
    project.save(undo.new_revision).unwrap();
    assert_eq!(project.read_revision(undo.new_revision).unwrap()["geometry"], original["geometry"]);
    drop(project);

    let mut project = Project::open(&path).unwrap();
    assert_eq!(project.undo(&request).unwrap(), undo);
    assert_eq!(project.history_status().redo_count, 1);
    let request = history_request(&project);
    let redo = project.redo(&request).unwrap();
    assert_eq!(project.redo(&request).unwrap(), redo);
    assert_eq!(project.read_revision(redo.new_revision).unwrap()["parent_revision_ids"],
        serde_json::json!([undo.new_revision]));
    assert_eq!(project.read_revision(redo.new_revision).unwrap()["geometry"],
        project.read_revision(adjusted.new_revision).unwrap()["geometry"]);
    assert_eq!(project.read_revision(initial).unwrap(), original);
    assert_eq!(project.history_status().undo_count, 1);
    assert!(!project.history_status().can_redo);
    assert_eq!(fs::read_dir(path.join("revisions")).unwrap().count(), 4);
}

/// @brief 검토한 미저장 개정의 바이트와 중복 명령 영수증을 독립 복구본에 보존한다.
#[test]
fn desktop_candidate_recovery_preserves_source_and_receipt()
{
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("원본");
    let parent = directory.path().join("복구 대상");
    fs::create_dir(&parent).unwrap();
    let project = Project::create(&source, &fixture()).unwrap();
    let saved = project.saved_revision();
    let normal = DesktopRecoveryPreview::read(&source).unwrap();
    assert!(matches!(normal.open_original(&source), Err(Error::Conflict(_))));
    drop(project);
    let mut project = normal.open_original(&source).unwrap();
    assert_eq!(project.head(), saved);
    project.move_conductor(&test_move(&project)).unwrap();
    let stale = DesktopRecoveryPreview::read(&source).unwrap();
    let request = test_move(&project);
    let candidate = project.move_conductor(&request).unwrap();
    let reviewed = DesktopRecoveryPreview::read(&source).unwrap();
    assert!(matches!(reviewed.publish_candidate(&source, &parent), Err(Error::Conflict(_))));
    drop(project);

    let state_path = source.join("state.json");
    let before = fs::read(&state_path).unwrap();
    assert!(matches!(normal.open_original(&source), Err(Error::Conflict(_))));
    assert!(matches!(stale.publish_candidate(&source, &parent), Err(Error::Conflict(_))));
    assert_eq!(fs::read_dir(&parent).unwrap().count(), 0);
    let destination = reviewed.publish_candidate(&source, &parent).unwrap();
    assert!(matches!(reviewed.publish_candidate(&source, &parent), Err(Error::Conflict(_))));
    assert_eq!(fs::read(&state_path).unwrap(), before);
    let mut reopened = Project::open(&destination).unwrap();
    assert_eq!(reopened.head(), candidate.new_revision);
    assert_eq!(reopened.saved_revision(), candidate.new_revision);
    assert_eq!(reopened.read_revision(saved).unwrap(), fixture());
    assert_eq!(reopened.move_conductor(&request).unwrap(), candidate);
    assert_eq!(reopened.head(), candidate.new_revision);

    let saved_parent = directory.path().join("정상 개정 대상");
    fs::create_dir(&saved_parent).unwrap();
    let saved_copy = reviewed.publish_saved(&source, &saved_parent).unwrap();
    let mut saved_copy = Project::open(&saved_copy).unwrap();
    assert_eq!(saved_copy.head(), saved);
    assert_eq!(saved_copy.saved_revision(), saved);
    assert_eq!(saved_copy.read_revision(saved).unwrap(), fixture());
    assert_eq!(saved_copy.read_revision(candidate.new_revision).unwrap(),
        reopened.read_revision(candidate.new_revision).unwrap());
    assert!(!saved_copy.history_status().can_undo);
    assert!(!saved_copy.history_status().can_redo);
    assert_eq!(saved_copy.move_conductor(&request).unwrap(), candidate);
    assert_eq!(saved_copy.head(), saved);
    let applied = saved_copy.move_conductor(&test_move(&saved_copy)).unwrap();
    assert_eq!(saved_copy.read_revision(applied.new_revision).unwrap()["parent_revision_ids"], json!([saved]));
    assert_eq!(fs::read(&state_path).unwrap(), before);
    let original = Project::open(&source).unwrap();
    assert_eq!(original.head(), candidate.new_revision);
    assert_eq!(original.saved_revision(), saved);
    drop(original);

    let candidate_file = format!("revisions/{}/project.json", candidate.new_revision);
    let mut damaged = fs::read(source.join(&candidate_file)).unwrap();
    damaged.push(b' ');
    fs::write(source.join(&candidate_file), &damaged).unwrap();
    let damaged_review = DesktopRecoveryPreview::read(&source).unwrap();
    let quarantined_parent = directory.path().join("손상 후보 검수");
    fs::create_dir(&quarantined_parent).unwrap();
    assert!(matches!(damaged_review.publish_candidate(&source, &quarantined_parent), Err(Error::Conflict(_))));
    let quarantined = damaged_review.publish_saved(&source, &quarantined_parent).unwrap();
    assert_eq!(fs::read(quarantined.join(&candidate_file)).unwrap(), damaged);
    assert_eq!(fs::read(source.join(&candidate_file)).unwrap(), damaged);
    assert_eq!(fs::read(&state_path).unwrap(), before);
    let mut recovered = Project::open(&quarantined).unwrap();
    assert_eq!(recovered.head(), saved);
    assert_eq!(recovered.saved_revision(), saved);
    assert!(matches!(recovered.read_revision(candidate.new_revision), Err(Error::Integrity(_))));
    assert_eq!(recovered.move_conductor(&request).unwrap(), candidate);
    assert_eq!(recovered.head(), saved);
    assert_eq!(tracewave_core::preview_project_archive(&recovered, true).unwrap()["revision_id"], json!(saved));
}

/// @brief 이전 형식의 최근 항목도 같은 저장 개정으로 확인하고 다른 프로젝트로 바뀐 경로는 보존한다.
#[test]
fn desktop_recent_relocation_checks_identity_and_updates_path()
{
    let directory = tempfile::tempdir().unwrap();
    let settings = directory.path().join("앱 상태");
    let source = directory.path().join("이전 경로");
    let destination = directory.path().join("새 경로");
    let other = directory.path().join("다른 프로젝트");
    let original = fixture();
    let mut unrelated = original.clone();
    unrelated["project_id"] = json!(Uuid::new_v4());
    unrelated["revision_id"] = json!(Uuid::new_v4());

    drop(Project::create(&source, &original).unwrap());
    DesktopRecentProject::remember(&settings, &source).unwrap();
    let settings_path = settings.join("recent-projects.json");
    let mut settings_data = read_json(&settings_path);
    settings_data[0].as_object_mut().unwrap().remove("project_id");
    fs::write(&settings_path, serde_json::to_vec(&settings_data).unwrap()).unwrap();
    fs::rename(&source, &destination).unwrap();
    drop(Project::create(&other, &unrelated).unwrap());

    let entry = DesktopRecentProject::load(&settings).unwrap().remove(0);
    assert!(matches!(entry.status, DesktopRecentStatus::Missing));
    assert!(matches!(entry.open_relocated(&other), Err(Error::Conflict(_))));
    let moved = entry.open_relocated(&destination).unwrap();
    assert_eq!(moved.read_revision(moved.saved_revision()).unwrap(), original);
    drop(moved);

    drop(Project::create(&source, &unrelated).unwrap());
    DesktopRecentProject::remember(&settings, &source).unwrap();
    entry.remember_relocated(&settings, &destination).unwrap();
    let paths = DesktopRecentProject::load(&settings).unwrap().into_iter().map(|item| item.path).collect::<Vec<_>>();
    assert_eq!(paths, [destination.canonicalize().unwrap(), source.canonicalize().unwrap()]);
}

#[test]
fn unpublished_file_is_ignored_on_reopen()
{
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("저장 복구");
    let original = fixture();
    let mut project = Project::create(&path, &original).unwrap();
    let first = project.head();
    let request = test_move(&project);
    let state = path.join("state.json");
    let backup = path.join("state-backup.json");

    fs::rename(&state, &backup).unwrap();
    fs::create_dir(&state).unwrap();
    assert!(matches!(project.move_conductor(&request), Err(Error::Io(_))));
    assert_eq!(project.head(), first);
    assert_eq!(project.saved_revision(), first);
    assert!(!project.history_status().can_undo);
    assert_eq!(fs::read_dir(path.join("revisions")).unwrap().count(), 2);
    fs::remove_dir(&state).unwrap();
    fs::rename(&backup, &state).unwrap();
    drop(project);

    let mut project = Project::open(&path).unwrap();
    assert_eq!(project.read_revision(project.head()).unwrap(), original);
    let retry = project.move_conductor(&request).unwrap();
    assert_eq!(coordinates(&project.read_revision(retry.new_revision).unwrap()),
        [0.002, 0.002, 0.011, 0.002]);
    assert_eq!(project.move_conductor(&request).unwrap(), retry);
}

#[test]
fn prior_document_is_preserved_when_edit_is_unavailable()
{
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("이전 스키마");
    let mut original = fixture();
    original["schema_version"] = serde_json::json!("rfad.project/0.5");
    let mut project = Project::create(&path, &original).unwrap();
    let first = project.head();
    assert!(matches!(project.move_conductor(&test_move(&project)), Err(Error::Version(_))));
    drop(project);
    let project = Project::open(&path).unwrap();
    assert_eq!(project.read_revision(first).unwrap(), original);
    assert_eq!(project.saved_revision(), first);
}

#[test]
#[ignore = "공개 RC10의 CAD 게시 결과와 봉인 파일이 필요합니다."]
fn published_rc10_mesh()
{
    let evidence = std::env::var_os("TRACEWAVE_RC10_CAD_EVIDENCE").unwrap();
    let evidence = Path::new(&evidence);
    let native = evidence.join("Rust CAD");
    let manifest_path = evidence.join("manifest.json");
    let initial = read_json(&evidence.join("initial.json"));
    let project = Project::create(&native, &initial).unwrap();
    let mut manifest = read_json(&manifest_path);
    for file in manifest["artifacts"].as_array().unwrap()
    {
        if !matches!(file["role"].as_str(), Some("display_mesh" | "sidecar"))
        {
            continue;
        }
        let relative = file["uri"].as_str().unwrap();
        let destination = native.join(relative);
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        fs::copy(evidence.join("RC10 CAD").join(relative), destination).unwrap();
    }
    let mesh = project.read_cad_mesh(&manifest_path).unwrap();
    assert_eq!(mesh.revision_id, project.head());
    let bodies = mesh.bodies.len();
    let triangles: usize = mesh.bodies.iter().map(|body| body.triangles.len()).sum();
    assert!(bodies > 1 && triangles > 10);
    assert_eq!(serde_json::json!(mesh.run_id), manifest["run_id"]);
    let input = &mut manifest["artifacts"].as_array_mut().unwrap().iter_mut()
        .find(|entry| entry["role"] == "display_mesh").unwrap()["sha256"];
    *input = serde_json::json!("00");
    let tampered = evidence.join("tampered-manifest.json");
    fs::write(&tampered, canonical_bytes(&manifest).unwrap()).unwrap();
    assert!(matches!(project.read_cad_mesh(&tampered), Err(Error::Integrity(_))));
    println!("CAD 실행 {}, 개정 {}, 몸체 {bodies}, 삼각형 {triangles}", mesh.run_id, mesh.revision_id);
}

#[test]
#[ignore = "OCCT 작업자와 공개 RC10의 고정 CAD 원본이 필요합니다."]
fn native_occt_roundtrip()
{
    let worker = std::env::var_os("TRACEWAVE_CAD_WORKER").unwrap();
    let evidence = std::env::var_os("TRACEWAVE_RC10_CAD_EVIDENCE").unwrap();
    let source = read_json(&Path::new(&evidence).join("initial.json"));
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("네이티브 CAD 한글");
    let project = Project::create(&path, &source).unwrap();
    let published = project.build_cad(Path::new(&worker)).unwrap();
    let manifest = read_json(&published);
    let first = project.read_cad_mesh(&published).unwrap();
    assert_eq!(first.revision_id, project.saved_revision());
    assert_eq!(first.bodies.len(), 3);
    assert_eq!(first.bodies.iter().map(|body| body.triangles.len()).sum::<usize>(), 692);
    assert_eq!(manifest["runtime"]["version"], "7.9.3");
    let check = read_json(&published.with_file_name("validation.json"));
    assert_eq!(check["status"], "passed_same_kernel");
    let bodies = check["bodies"].as_array().unwrap();
    let independent = [2400.0, (9.0 * 0.5 + std::f64::consts::PI * 0.25_f64.powi(2)) * 0.035];
    for (body, expected) in bodies.iter().zip([independent[0], independent[1], independent[1]])
    {
        assert!((body["volume_mm3"].as_f64().unwrap() - expected).abs() < 1e-8);
    }
    assert_eq!(project.read_revision(project.saved_revision()).unwrap(), source);
    let published_bytes = fs::read(&published).unwrap();
    let destination = published.parent().unwrap().parent().unwrap();
    assert!(project.build_cad(Path::new(env!("CARGO_BIN_EXE_tracewave-core"))).is_err());
    assert_eq!(fs::read_dir(destination).unwrap().count(), 1);
    assert_eq!(fs::read(&published).unwrap(), published_bytes);

    let path = directory.path().join("부호 있는 원호");
    let mut curved = source;
    let quantity = |number, dimension, unit| serde_json::json!({
        "value_si":number,"dimension":dimension,"display_unit":unit,"status":"user_entered","source_refs":[],
    });
    for (index, geometry) in curved["geometry"].as_array_mut().unwrap().iter_mut().enumerate()
    {
        let shape = geometry.as_object_mut().unwrap();
        shape.remove("start");
        shape.remove("end");
        geometry["kind"] = serde_json::json!("arc_path");
        geometry["center"] = serde_json::json!([
            quantity(0.010 + index as f64 * 0.020, "length", "mm"), quantity(0.015, "length", "mm"),
        ]);
        geometry["radius"] = quantity(0.004, "length", "mm");
        geometry["start_angle"] = quantity(0.0, "angle", "deg");
        let sign = if index == 0 { 1.0 } else { -1.0 };
        geometry["sweep_angle"] = quantity(sign * std::f64::consts::FRAC_PI_2, "angle", "deg");
    }
    let project = Project::create(&path, &curved).unwrap();
    let published = project.build_cad(Path::new(&worker)).unwrap();
    let check = read_json(&published.with_file_name("validation.json"));
    let expected = (4.0 * std::f64::consts::FRAC_PI_2 * 0.5
        + std::f64::consts::PI * 0.25_f64.powi(2)) * 0.035;
    for body in check["bodies"].as_array().unwrap().iter().skip(1)
    {
        assert!((body["volume_mm3"].as_f64().unwrap() - expected).abs() < 1e-8);
        assert_eq!(body["solid_count"], 1);
    }
    assert_eq!(project.read_cad_mesh(&published).unwrap().bodies.len(), 3);
    println!("RC10과 같은 세 몸체 및 692 삼각형, 원호 ±90° 부피 {expected:.12} mm³");
}

#[test]
#[ignore = "OCCT 작업자와 공개 RC10의 고정 CAD 원본이 필요합니다."]
fn native_occt_via_contacts()
{
    let worker = std::env::var_os("TRACEWAVE_CAD_WORKER").unwrap();
    let evidence = std::env::var_os("TRACEWAVE_RC10_CAD_EVIDENCE").unwrap();
    let mut document = read_json(&Path::new(&evidence).join("initial.json"));
    let fixture = tempfile::tempdir().unwrap();
    let q = |value, dimension, unit| serde_json::json!({
        "value_si":value,"dimension":dimension,"display_unit":unit,"status":"user_entered","source_refs":[],
    });
    let mm = |value| q(value * 0.001, "length", "mm");
    let angle = q(0., "angle", "deg");
    let board_frame = document["frames"]["board"]["id"].clone();
    let top = document["stackup"][1]["id"].clone();
    let bottom = Uuid::from_u128(33);
    let mat = document["stackup"][1]["material_id"].clone();
    let net = document["geometry"][0]["net_id"].clone();
    document["stackup"].as_array_mut().unwrap().insert(0, serde_json::json!({
        "id":bottom,"name":"하부 도체","role":"conductor","order":0,"material_id":mat,
        "z_min":mm(-1.035),"thickness":mm(0.035),
    }));
    document["stackup"][1]["order"] = serde_json::json!(1);
    document["stackup"][2]["order"] = serde_json::json!(2);
    let pad_ids = [Uuid::from_u128(34), Uuid::from_u128(35)];
    let shapes = document["geometry"].as_array_mut().unwrap();
    for (index, (id, layer)) in pad_ids.iter().zip([serde_json::json!(bottom), top.clone()]).enumerate()
    {
        shapes.push(serde_json::json!({
            "id":id,"layer_id":layer,"frame_id":board_frame,"kind":"pad","role":"conductor",
            "net_id":net,"include_in_em":true,"include_in_export":true,"material_ref":null,"source_ref":null,
            "pad_shape":if index == 0 { "circle" } else { "rectangle" },
            "center":[mm(12.),mm(12.)],"size":[mm(1.6),mm(1.6)],"rotation":angle,
        }));
    }
    let via = Uuid::from_u128(36);
    shapes.push(serde_json::json!({
        "id":via,"layer_id":top,"end_layer_id":bottom,"frame_id":board_frame,"kind":"via","role":"conductor",
        "net_id":net,"include_in_em":true,"include_in_export":true,"material_ref":null,"source_ref":null,
        "center":[mm(12.),mm(12.)],"finished_hole_diameter":mm(0.6),
        "plating_thickness":mm(0.05),"tool_hole_diameter":mm(0.7),"pad_ids":pad_ids,"fill":"none",
    }));
    let path = fixture.path().join("양단 비아 CAD");
    let project = Project::create(&path, &document).unwrap();
    let manifest = project.build_cad(Path::new(&worker)).unwrap();
    let mesh = project.read_cad_mesh(&manifest).unwrap();
    assert_eq!(mesh.bodies.len(), 6);
    assert!(mesh.bodies.iter().find(|body| body.identity.role == "dielectric").unwrap().identity.source_entity_ids.contains(&via));
    let checked = read_json(&manifest.with_file_name("validation.json"));
    let contacts = checked["via_contacts"].as_array().unwrap();
    assert_eq!(contacts.len(), 2);
    for (index, contact) in contacts.iter().enumerate()
    {
        assert_eq!(contact["barrel"], serde_json::json!(via));
        assert_eq!(contact["pad"], serde_json::json!(pad_ids[index]));
        assert!(contact["distance_mm"].as_f64().unwrap() <= 1e-6);
    }
    let barrel = checked["bodies"].as_array().unwrap().iter()
        .find(|body| body["id"] == serde_json::json!(via)).unwrap();
    let expected = std::f64::consts::PI * (0.35_f64.powi(2) - 0.30_f64.powi(2)) * 1.07;
    assert!((barrel["volume_mm3"].as_f64().unwrap() - expected).abs() < 1e-8);
    println!("비아 부피 {expected:.12} mm³, 접촉 {contacts:?}");

    let last = document["geometry"].as_array_mut().unwrap().last_mut().unwrap();
    last["tool_hole_diameter"] = mm(0.9);
    let invalid = Project::create(&fixture.path().join("공구 범위 불일치"), &document).unwrap();
    assert!(matches!(invalid.build_cad(Path::new(&worker)), Err(Error::Geometry(_))));

    document["geometry"].as_array_mut().unwrap().pop();
    let hole = Uuid::from_u128(37);
    document["pcb"] = serde_json::json!({"schema":"rfad.pcb/0.1","holes":[{
        "id":hole,"frame_id":board_frame,"name":"독립 관통 도금 슬롯",
        "shape":{"kind":"capsule","center":[mm(12.),mm(12.)],"finished_length":mm(0.8),"finished_width":mm(0.6),"rotation":angle},
        "span":{"kind":"through_base_stackup"},"tool_diameter":mm(0.7),
        "plating":{"state":"plated","thickness":mm(0.05),"material_ref":mat,"net_id":net,"pad_ids":pad_ids},
        "origin":null,"source_refs":[],"surface_cut_ids":[],
    }],"footprints":[],"artwork_layers":[],"apertures":[],"keepouts":[],"imports":[]});
    let plated = Project::create(&fixture.path().join("양단 도금 슬롯 CAD"), &document).unwrap();
    let manifest = plated.build_cad(Path::new(&worker)).unwrap();
    let checked = read_json(&manifest.with_file_name("validation.json"));
    let contacts = checked["via_contacts"].as_array().unwrap();
    assert_eq!(contacts.len(),2);
    for (index,contact) in contacts.iter().enumerate()
    {
        assert_eq!(contact["barrel"],serde_json::json!(hole));
        assert_eq!(contact["pad"],serde_json::json!(pad_ids[index]));
        assert!(contact["distance_mm"].as_f64().unwrap() <= 1e-6);
    }
    let barrel = checked["bodies"].as_array().unwrap().iter().find(|body| body["id"] == serde_json::json!(hole)).unwrap();
    assert!((barrel["volume_mm3"].as_f64().unwrap() - expected - 0.2 * 0.1 * 1.07).abs() < 1e-8);
    assert_eq!(plated.read_revision(plated.saved_revision()).unwrap(),document);
    let pad = document["geometry"].as_array_mut().unwrap().iter_mut()
        .find(|shape| shape["id"] == serde_json::json!(pad_ids[0])).unwrap();
    pad["size"] = serde_json::json!([mm(0.3),mm(0.3)]);
    let invalid = Project::create(&fixture.path().join("도금 슬롯 패드 여유 없음"), &document).unwrap();
    assert!(matches!(invalid.build_cad(Path::new(&worker)), Err(Error::Connectivity(_))));
}

#[test]
#[ignore = "공개 RC10에서 획득한 비교 증거 폴더가 필요합니다."]
fn public_rc10()
{
    let evidence = std::env::var_os("TRACEWAVE_RC10_EVIDENCE").unwrap();
    let evidence = Path::new(&evidence);
    let path = evidence.join("Rust 작업 영역").join("도체 이동");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let initial = read_json(&evidence.join("initial.json"));
    let rc10 = read_json(&evidence.join("request.json"));
    let reference = read_json(&evidence.join("result.json"));
    let mut project = Project::create(&path, &initial).unwrap();
    let first = project.head();
    let request = MoveRequest {
        request_key: serde_json::from_value(rc10["request_key"].clone()).unwrap(),
        command_id: serde_json::from_value(rc10["input"]["command_id"].clone()).unwrap(),
        expected_revision: serde_json::from_value(rc10["input"]["expected_revision"].clone()).unwrap(),
        geometry_id: serde_json::from_value(rc10["input"]["values"]["id"].clone()).unwrap(),
        dx_mm: rc10["input"]["values"]["dx_mm"].as_f64().unwrap(),
        dy_mm: rc10["input"]["values"]["dy_mm"].as_f64().unwrap(),
    };
    let dataset = serde_json::from_value(initial["extensions"]["rfad.network-library"]["datasets"][0]["id"].clone()).unwrap();
    let mut artifacts = Vec::new();
    for (kind, entry) in reference["artifacts"].as_object().unwrap()
    {
        let relative = entry["uri"].as_str().unwrap();
        let file = path.join(relative);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::copy(evidence.join("artifacts").join(relative), &file).unwrap();
        artifacts.push((kind, project.read_network_artifact(first, dataset, kind).unwrap(), file));
    }
    let receipt = project.move_conductor(&request).unwrap();
    let saved = project.save(receipt.new_revision).unwrap().clone();
    drop(project);

    let mut project = Project::open(&path).unwrap();
    let reopened = project.read_revision(project.saved_revision()).unwrap();
    assert_eq!(project.saved_revision(), receipt.new_revision);
    assert_eq!(project.head(), project.saved_revision());
    let datasets = project.network_datasets(saved.id).unwrap();
    assert_eq!(datasets[0].id, dataset);
    let curve = project.reflection(saved.id, dataset).unwrap();
    assert_eq!(curve.reference_plane.as_deref(), Some("시험 기준면"));
    assert_eq!(curve.sample_index(1.5e9), Some(0));
    assert_eq!(curve.sample_index(1.500000001e9), Some(1));
    assert_eq!(curve.samples[0].value, Some([0.125, -0.25]));
    assert_eq!(curve.samples[1].value, Some([-0.375, 0.5]));
    assert_eq!(canonical_hash(&reopened).unwrap(), receipt.revision_hash);
    let mut mapped = reopened.clone();
    let expected = read_json(&evidence.join("moved.json"));
    mapped["revision_id"] = expected["revision_id"].clone();
    mapped["metadata"]["modified_at"] = expected["metadata"]["modified_at"].clone();
    assert_eq!(canonical_bytes(&mapped).unwrap(), fs::read(evidence.join("moved.json")).unwrap());
    let rc10_receipt = read_json(&evidence.join("receipt.json"));
    assert_eq!(canonical_hash(&mapped).unwrap(), rc10_receipt["revision_hash"].as_str().unwrap());
    assert_eq!(serde_json::json!(receipt.changed_ids), rc10_receipt["changed_ids"]);
    assert_eq!(serde_json::json!(receipt.project_id), rc10_receipt["project_id"]);
    assert_eq!(project.move_conductor(&request).unwrap(), receipt);
    assert_eq!(project.revision(project.saved_revision()).unwrap(), &saved);
    assert_eq!(fs::read_dir(path.join("revisions")).unwrap().count(), 2);
    assert_eq!(canonical_bytes(&project.read_revision(first).unwrap()).unwrap(), fs::read(evidence.join("initial.json")).unwrap());
    for (kind, bytes, file) in artifacts
    {
        assert_eq!(project.read_network_artifact(first, dataset, kind).unwrap(), bytes);
        assert_eq!(project.read_network_artifact(saved.id, dataset, kind).unwrap(), bytes);
        if kind == "dataset"
        {
            let content: Value = serde_json::from_slice(&bytes).unwrap();
            let samples = reference["page"]["samples"].as_array().unwrap();
            for (index, sample) in samples.iter().enumerate()
            {
                assert_eq!(content["frequency_hz"][index], sample["frequency_hz"]);
                assert_eq!(content["values_ri"][index][0][0], serde_json::json!([sample["real"], sample["imag"]]));
            }
        }
        assert_eq!(fs::read(file).unwrap(), bytes);
    }
    println!("최초 개정 {first}, 저장 개정 {}, SHA-256 {}, 좌표 {:?} m", saved.id, saved.sha256, coordinates(&reopened));
}

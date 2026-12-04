//! @brief Windows 한글 경로의 초기 개정과 실제 저장 및 재사용을 검증한다.

use serde_json::Value;
use std::fs;
use std::path::Path;
use tracewave_core::{Error, HistoryRequest, MoveRequest, Project, canonical_bytes, canonical_hash};
use uuid::Uuid;

const FIXTURE: &[u8] = include_bytes!("fixtures/initial.json");

fn fixture() -> Value
{
    serde_json::from_slice(FIXTURE).unwrap()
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

//! @brief 실제 openEMS 두 포트 여기·취소·재시도에서 게시 경계를 확인한다.

use serde_json::Value;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tracewave_core::{Error, MoveRequest, Project};
use uuid::Uuid;

#[test]
#[ignore = "공식 openEMS 0.37.0 Windows 실행 파일이 필요합니다."]
fn native_openems_two_port()
{
    let binary = std::env::var_os("TRACEWAVE_OPENEMS").unwrap();
    let binary = Path::new(&binary);
    let temporary = tempfile::tempdir().unwrap();
    let folder = temporary.path().join("복소 산출물 시험");
    let initial = serde_json::from_slice(include_bytes!("fixtures/initial.json")).unwrap();
    let mut project = Project::create(&folder, &initial).unwrap();
    let input = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/two_port.json");
    let cancelled = AtomicBool::new(false);
    let published = project.solve_openems(binary, &input, &cancelled).unwrap();
    let result = fs::read(&published).unwrap();
    let manifest: Value = serde_json::from_slice(&result).unwrap();
    let network: Value = serde_json::from_slice(&fs::read(published.with_file_name("network.json")).unwrap()).unwrap();
    assert_eq!(manifest["runs"][0]["statistics"]["state"], "end_criterion_reached");
    assert_eq!(manifest["runs"][1]["statistics"]["state"], "end_criterion_reached");
    assert_eq!(network["frequency_hz"].as_array().unwrap().len(), 31);
    assert_eq!(network["z0_ohm"][0], serde_json::json!([[50.0, 0.0], [75.0, 0.0]]));
    assert_eq!(network["values_ri"].as_array().unwrap().len(), 31);
    let mut count = 0;
    for sample in network["values_ri"].as_array().unwrap()
    {
        for row in sample.as_array().unwrap()
        {
            for value in row.as_array().unwrap()
            {
                assert!(value[0].as_f64().unwrap().is_finite() && value[1].as_f64().unwrap().is_finite());
                count += 1;
            }
        }
    }
    assert_eq!(count, 124);
    let touchstone = fs::read_to_string(published.with_file_name("network.s2p")).unwrap();
    let lines: Vec<_> = touchstone.lines().collect();
    assert_eq!(&lines[..8], &[
        "[Version] 2.0", "# Hz S RI R 50", "[Number of Ports] 2", "[Two-Port Data Order] 12_21",
        "[Number of Frequencies] 31", "[Reference] 50 75", "[Matrix Format] Full", "[Network Data]",
    ]);
    assert_eq!(lines.len(), 40);
    for (index, row) in lines[8..39].iter().enumerate()
    {
        let fields: Vec<f64> = row.split_ascii_whitespace().map(|field| field.parse().unwrap()).collect();
        let values = network["values_ri"][index].as_array().unwrap().iter()
            .flat_map(|row| row.as_array().unwrap()).flat_map(|value| value.as_array().unwrap())
            .map(|component| component.as_f64().unwrap());
        let expected: Vec<_> = std::iter::once(network["frequency_hz"][index].as_f64().unwrap()).chain(values).collect();
        assert_eq!(fields, expected);
    }
    assert_eq!(lines[39], "[End]");
    let sealed = fs::read(published.with_file_name("network.json")).unwrap();
    std::thread::scope(|scope| {
        let observed = scope.spawn(|| {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(20)
            {
                for entry in fs::read_dir(&folder).unwrap()
                {
                    let entry = entry.unwrap();
                    if entry.file_name().to_string_lossy().starts_with("openems-")
                    {
                        let log = entry.path().join("output/excitation-1/native.log");
                        if fs::read_to_string(log).is_ok_and(|text| text.contains("Running FDTD engine"))
                        {
                            cancelled.store(true, Ordering::Release);
                            return true;
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            cancelled.store(true, Ordering::Release);
            false
        });
        assert!(matches!(project.solve_openems(binary, &input, &cancelled), Err(Error::Cancelled(_))));
        assert!(observed.join().unwrap());
    });
    assert_eq!(fs::read_dir(folder.join("runs")).unwrap().count(), 1);
    assert_eq!(fs::read(&published).unwrap(), result);
    assert_eq!(fs::read(published.with_file_name("network.json")).unwrap(), sealed);
    cancelled.store(false, Ordering::Release);
    let retried = project.solve_openems(binary, &input, &cancelled).unwrap();
    assert_ne!(published, retried);
    assert_eq!(fs::read_dir(folder.join("runs")).unwrap().count(), 2);
    let new_network: Value = serde_json::from_slice(&fs::read(retried.with_file_name("network.json")).unwrap()).unwrap();
    assert_eq!(network["values_ri"], new_network["values_ri"]);
    let original_revision = project.saved_revision();
    let receipt = project.move_conductor(&MoveRequest {
        request_key: Uuid::new_v4(), command_id: Uuid::new_v4(), geometry_id: Uuid::from_u128(3),
        expected_revision: original_revision, dx_mm: 1.0, dy_mm: 0.0,
    }).unwrap();
    project.save(receipt.new_revision).unwrap();
    drop(project);
    let project = Project::open(&folder).unwrap();
    assert_ne!(project.saved_revision(), original_revision);
    let results = project.openems_datasets().unwrap();
    let first_id = serde_json::from_value(manifest["provenance"]["run_id"].clone()).unwrap();
    let retry_id = serde_json::from_value(new_network["provenance"]["run_id"].clone()).unwrap();
    assert_eq!(results.iter().map(|item| item.id).collect::<Vec<_>>(), [retry_id, first_id]);
    assert!(results.iter().all(|item| item.created_revision == original_revision));
    assert_eq!(project.openems_network(first_id).unwrap(), network);
    let trace = project.openems_reflection(first_id).unwrap();
    assert_eq!(trace.samples.len(), 31);
    assert_eq!(trace.samples[0].frequency_hz, 1e9);
    assert_eq!(trace.samples[0].value, Some(serde_json::from_value(network["values_ri"][0][0][0].clone()).unwrap()));
    assert_eq!(trace.reference_plane.as_deref(), network["reference_planes"][0].as_str());
    fs::write(published.with_file_name("network.json"), b"{}").unwrap();
    assert!(matches!(project.openems_network(first_id), Err(Error::Integrity(_))));
    assert_eq!(project.openems_network(retry_id).unwrap(), new_network);
    assert_eq!(fs::read_dir(folder.join("runs")).unwrap().count(), 2);
    println!("네이티브 두 여기 {:?}, 1 GHz 행렬 {}, 조건수 {}",
        manifest["runs"], network["values_ri"][0], network["conditions"]["max_incident_matrix_condition"]);
}

#[test]
#[ignore = "공식 openEMS 0.37.0 Windows 실행 파일이 필요합니다."]
fn native_openems_saved_pcb()
{
    let binary = std::env::var_os("TRACEWAVE_OPENEMS").unwrap();
    let binary = Path::new(&binary);
    let temporary = tempfile::tempdir().unwrap();
    let mut document: Value = serde_json::from_slice(include_bytes!("fixtures/initial.json")).unwrap();
    let case: Value = serde_json::from_slice(include_bytes!("fixtures/two_port.json")).unwrap();
    let cancelled = AtomicBool::new(false);
    let quantity = |value_si, dimension, display_unit| serde_json::json!({
        "value_si":value_si,"dimension":dimension,"display_unit":display_unit,
        "status":"user_entered","source_refs":["2포트 저장 PCB 대조의 명시적 사용자 입력"],
    });
    let length = |mm| quantity(mm * 0.001, "length", "mm");
    let band = serde_json::json!({"min":quantity(1e9, "frequency", "GHz"),"max":quantity(4e9, "frequency", "GHz")});
    let layer = |id, name, role, order, z, t, material| serde_json::json!({
        "id":Uuid::from_u128(id),"name":name,"role":role,"order":order,"z_min":length(z),"thickness":length(t),
        "material_id":material
    });
    let material = Uuid::from_u128(81);
    let frame = document["board"]["frame_id"].clone();
    document["board"]["outline"] = serde_json::json!({"kind":"rectangle","width":length(30.),"height":length(10.)});
    document["stackup"] = serde_json::json!([
        layer(82,"하부 도체","conductor",0,-0.035,0.035,None),
        layer(83,"유전체","dielectric",1,0.,1.,Some(material)),
        layer(84,"상부 도체","conductor",2,1.,0.035,None),
    ]);
    document["materials"] = serde_json::json!([{
        "id":material,"name":"대조용 상수 유전체","model":"isotropic_constant",
        "epsilon_r":quantity(3.2,"dimensionless","1"),"tan_delta":quantity(0.,"dimensionless","1"),
        "conductivity":quantity(0.,"conductivity","S/m"),"validity_hz":band,
        "source_refs":["대조용 상수 유전체"],"assumptions":["명시한 수치 검증용 물성"],
    }]);
    let net = |id, name| serde_json::json!({"id":Uuid::from_u128(id),"name":name});
    document["nets"] = serde_json::json!([net(85, "기준"),net(86, "신호")]);
    let ground = Uuid::from_u128(87);
    let signal = Uuid::from_u128(88);
    let pad = |id, layer, net, role, size: [f64; 2]| serde_json::json!({
        "id":id,"kind":"pad","role":role,"pad_shape":"rectangle","layer_id":Uuid::from_u128(layer),
        "net_id":Uuid::from_u128(net),"frame_id":frame,"source_ref":"저장 PCB 대조 형상",
        "include_in_em":true,"include_in_export":true,"material_ref":null,
        "center":[length(15.),length(5.)],"size":[length(size[0]),length(size[1])],
        "rotation":quantity(0.,"angle","deg"),
    });
    document["geometry"] = serde_json::json!([pad(ground,82,85,"ground",[30.,10.]),
        pad(signal,84,86,"feed",[20.,2.])]);
    document["ports"] = serde_json::json!([0,1].map(|i| {
        let port = &case["ports"][i];
        let x = port["start_mm"][0].as_f64().unwrap() + 5.;
        serde_json::json!({
            "id":port["id"],"name":port["name"],"kind":"lumped","direction":[0,0,1],"polarity":1,
            "reference_plane":format!("x={x} mm의 종단"),"validity_hz":band,
            "reference_geometry_id":ground,"positive_geometry_id":signal,
            "resistance":quantity(port["resistance_ohm"].as_f64().unwrap(), "impedance", "ohm"),
            "excitation_box":{"start":[length(x),length(5.),length(0.)],"stop":[length(x),length(5.),length(1.)]},
        })
    }));
    let mesh = case["mesh_mm"].as_array().unwrap().iter().enumerate().map(|(i, axis)| {
        axis.as_array().unwrap().iter().map(|value| value.as_f64().unwrap() + if i < 2 {5.} else {0.})
            .collect::<Vec<_>>()
    }).collect::<Vec<_>>();
    let settings = serde_json::json!({
        "schema":"tracewave.openems-pcb/0.1","name":"저장 PCB의 두 수직 급전","conductor_model":"pec","mesh_mm":mesh,
        "frequency_hz":case["frequency_hz"],"gaussian_hz":case["gaussian_hz"],
        "timesteps":case["timesteps"],"end_criterion":case["end_criterion"],
    });
    let input = temporary.path().join("저장 PCB 해석 조건.json");
    let conditions = tracewave_core::canonical_bytes(&settings).unwrap();
    fs::write(&input, &conditions).unwrap();
    let project_path = temporary.path().join("저장한 해석 원본");
    drop(Project::create(&project_path, &document).unwrap());
    let project = Project::open(&project_path).unwrap();
    let projected = project.solve_openems(binary, &input, &cancelled).unwrap();
    let projected_manifest: Value = serde_json::from_slice(&fs::read(&projected).unwrap()).unwrap();
    assert_eq!(projected_manifest["provenance"]["input_scope"], "saved_pcb");
    assert_eq!(projected_manifest["provenance"]["source_hash"], tracewave_core::canonical_hash(&document).unwrap());
    assert_eq!(fs::read(projected.with_file_name("settings.json")).unwrap(), conditions);
    let mapping: Value = serde_json::from_slice(&fs::read(projected.with_file_name("projection.json")).unwrap()).unwrap();
    assert_eq!(mapping["property_sources"][2]["material_id"], serde_json::json!(material));
    assert_eq!(mapping["ports"][0]["positive_geometry_id"], serde_json::json!(signal));
    assert_eq!(mapping["ports"][1]["reference_geometry_id"], serde_json::json!(ground));
    let run = serde_json::from_value(projected_manifest["provenance"]["run_id"].clone()).unwrap();
    let actual = project.openems_network(run).unwrap();
    assert_eq!(actual["reference_planes"], serde_json::json!(["x=5 mm의 종단","x=25 mm의 종단"]));

    let comparison_input = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/two_port.json");
    let comparison = project.solve_openems(binary, &comparison_input, &cancelled).unwrap();
    let reference: Value = serde_json::from_slice(&fs::read(comparison.with_file_name("network.json")).unwrap()).unwrap();
    let mut max_delta: f64 = 0.;
    let actual: Vec<[[[f64; 2]; 2]; 2]> = serde_json::from_value(actual["values_ri"].clone()).unwrap();
    let reference: Vec<[[[f64; 2]; 2]; 2]> = serde_json::from_value(reference["values_ri"].clone()).unwrap();
    for (actual, expected) in actual.iter().flatten().flatten().zip(reference.iter().flatten().flatten())
    {
        max_delta = max_delta.max((actual[0] - expected[0]).hypot(actual[1] - expected[1]));
    }
    assert!(max_delta < 1e-8, "평행 이동한 두 포트 행렬의 최대 차이 {max_delta:e}");
    assert_eq!(project.read_revision(project.saved_revision()).unwrap(), document);

    let mut disconnected = document;
    disconnected["ports"][0]["positive_geometry_id"] = serde_json::json!(ground);
    let invalid = Project::create(&temporary.path().join("급전이 떨어진 PCB"), &disconnected).unwrap();
    assert!(matches!(invalid.solve_openems(binary, &input, &cancelled), Err(Error::Geometry(_))));
    assert!(invalid.openems_datasets().unwrap().is_empty());
    println!("저장 PCB와 평행 이동한 명시 입력의 복소 차이 {max_delta:e}");
}

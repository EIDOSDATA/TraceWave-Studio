//! @brief 실제 openEMS 두 포트 여기·취소·재시도에서 게시 경계를 확인한다.

use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tracewave_core::{Error, MoveRequest, Project};
use uuid::Uuid;

mod support;
use support::{Client, rpc};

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
    let mut display_only = document["geometry"][0].clone();
    display_only["id"] = json!(Uuid::from_u128(89));
    display_only["include_in_em"] = json!(false);
    document["geometry"] = serde_json::json!([pad(ground,82,85,"ground",[30.,10.]),
        pad(signal,84,86,"feed",[20.,2.]), display_only]);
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
    let (prepared_xml, cell_count, published) = public_plan_and_preparation(&project_path, &document, &settings);
    let project = Project::open(&project_path).unwrap();
    let projected = project.solve_openems(binary, &input, &cancelled).unwrap();
    let projected_manifest: Value = serde_json::from_slice(&fs::read(&projected).unwrap()).unwrap();
    assert_eq!(projected_manifest["provenance"]["input_scope"], "saved_pcb");
    assert_eq!(projected_manifest["provenance"]["source_hash"], tracewave_core::canonical_hash(&document).unwrap());
    assert_eq!(fs::read(projected.with_file_name("settings.json")).unwrap(), conditions);
    for (ordinal, expected) in prepared_xml.iter().enumerate()
    {
        assert_eq!(fs::read(projected.parent().unwrap().join(format!("excitation-{}/pcb.xml", ordinal + 1))).unwrap(), *expected);
    }
    let mapping: Value = serde_json::from_slice(&fs::read(projected.with_file_name("projection.json")).unwrap()).unwrap();
    assert_eq!(mapping["property_sources"][2]["material_id"], serde_json::json!(material));
    assert_eq!(mapping["ports"][0]["positive_geometry_id"], serde_json::json!(signal));
    assert_eq!(mapping["ports"][1]["reference_geometry_id"], serde_json::json!(ground));
    let run = serde_json::from_value(projected_manifest["provenance"]["run_id"].clone()).unwrap();
    let actual = project.openems_network(run).unwrap();
    assert_eq!(project.openems_network(published).unwrap()["values_ri"], actual["values_ri"]);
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
    println!("공개 계획 셀 {cell_count}개, 두 준비 XML과 실제 openEMS 입력 일치, 복소 차이 {max_delta:e}");
}

fn public_plan_and_preparation(path: &Path, document: &Value, settings: &Value) -> ([Vec<u8>; 2], u64, Uuid)
{
    use sha2::{Digest, Sha256};
    let mut client = Client::start("serve", path);
    let context = json!({"project_id":document["project_id"]});
    let envelope = |context, input| json!({"contract_version":"rfad.api/2.0","context":context,"input":input});
    let capabilities = client.call(rpc("capabilities.get", envelope(json!({}), json!({}))));
    assert_eq!(capabilities["result"]["solver_profile"]["runtime_configured"], true);
    let epoch = &capabilities["result"]["idempotency_policy"]["request_key_epoch"];
    let change = |key, input| json!({
        "contract_version":"rfad.api/2.0","context":context,"input":input,"request_key_epoch":epoch,"request_key":key,
    });
    let open = |peer: &mut Client, job: &Value| {
        let response = peer.call(rpc("job.status", envelope(json!({}), json!({"job_id":job["job_id"]}))));
        assert_eq!(response["result"]["state"], "completed", "{response}");
        response["result"]["events"][2]["operation_result"].clone()
    };
    let snapshot = client.call(rpc("snapshot.create", change("시험의 봉인 기준 개정", json!({"expected_revision":document["revision_id"]}))));
    let snapshot = open(&mut client, &snapshot["result"]);
    let plan_input = json!({"analysis_profile":"tracewave.openems-pcb/0.1","runtime_profile":"auto","settings":settings,
        "snapshot":{"snapshot_id":snapshot["snapshot_id"],"content_hash":snapshot["content_hash"]}});
    let plan_call = change("두 포트 계획", plan_input);
    let job = client.call(rpc("solver.plan", plan_call.clone()));
    assert_eq!(job["result"]["state"], "queued", "{job}");
    let response = open(&mut client, &job["result"]);
    let plan_ref = &response["analysis_plan"];
    let read_artifact = |reference: &Value| {
        let bytes = fs::read(path.join(reference["uri"].as_str().unwrap())).unwrap();
        assert_eq!(reference["bytes"], bytes.len());
        assert_eq!(reference["sha256"], format!("{:x}", Sha256::digest(&bytes)));
        bytes
    };
    let original_plan = read_artifact(&plan_ref["artifact"]);
    let plan: Value = serde_json::from_slice(&original_plan).unwrap();
    assert_eq!(plan["source_semantics"], *document);
    assert_eq!(plan["snapshot"]["content_hash"], snapshot["content_hash"]);
    assert_eq!(plan["case"]["settings"], *settings);
    assert_eq!(plan["case"]["native"]["ports"][0]["resistance_ohm"], 50.0);
    assert_eq!(plan["case"]["native"]["ports"][1]["resistance_ohm"], 75.0);
    assert_eq!(tracewave_core::canonical_hash(&plan).unwrap(), plan_ref["content_hash"]);
    let native_input = json!({"analysis_plan":{"plan_id":plan_ref["plan_id"],"content_hash":plan_ref["content_hash"]},
        "budget":{"timeout_seconds":20}});
    let mut rejected = native_input.clone();
    rejected["analysis_plan"]["content_hash"] = json!("0".repeat(64));
    assert_eq!(client.call(rpc("solver.prepare", change("해시가 다른 계획", rejected)))["error"]["data"]["domain_code"], "E_HASH");
    let mut rejected = native_input.clone();
    rejected["budget"]["timeout_seconds"] = json!(241);
    assert_eq!(client.call(rpc("solver.prepare", change("예산 초과", rejected)))["error"]["data"]["domain_code"], "E_RESOURCE");
    drop(client);

    let mut client = Client::start("mcp", path);
    client.call(rpc("initialize", json!({"protocolVersion":"2025-11-25"})));
    client.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    let tool = |peer: &mut Client, method: &str, mut args: Value| {
        args.as_object_mut().unwrap().remove("contract_version");
        let reply = peer.call(rpc("tools/call", json!({"name":method,"arguments":args})));
        assert_eq!(reply["result"]["isError"], false, "{reply}");
        reply["result"]["structuredContent"].clone()
    };
    assert_eq!(tool(&mut client, "solver.plan", plan_call), job["result"]);
    let prepare_call = change("네이티브 XML 준비", native_input.clone());
    let prepared = tool(&mut client, "solver.prepare", prepare_call.clone());
    assert_eq!(tool(&mut client, "solver.prepare", prepare_call), prepared);
    let status = tool(&mut client, "job.status", envelope(json!({}), json!({"job_id":prepared["job_id"]})));
    assert_eq!(status["state"], "completed", "{status}");
    assert_eq!(status["artifacts"].as_array().unwrap().len(), 4);
    let published = &status["events"][2]["operation_result"];
    let prepared_plan: Value = serde_json::from_slice(&read_artifact(&published["prepared_plan"]["artifact"])).unwrap();
    let report: Value = serde_json::from_slice(&read_artifact(&published["preparation_artifact"])).unwrap();
    assert_eq!(prepared_plan["analysis_plan"], *plan_ref);
    assert_eq!(prepared_plan["snapshot"]["content_hash"], snapshot["content_hash"]);
    assert_eq!(report["mesh_statistics"]["cells"], plan["resource_estimate"]["cells"]);
    assert_eq!(read_artifact(&plan_ref["artifact"]), original_plan);
    let xml = [read_artifact(&report["native_input"][0]), read_artifact(&report["native_input"][1])];
    let submit = json!({"task_plan":{"kind":"em_analysis","execution_mode":"solve_and_postprocess",
        "prepared_plan":{"prepared_plan_id":published["prepared_plan"]["prepared_plan_id"],
            "content_hash":published["prepared_plan"]["content_hash"]}},"budget":{"timeout_seconds":20}});
    let submit_call = change("네이티브 공개 실행", submit.clone());
    let first = tool(&mut client, "job.submit", submit_call.clone());
    let poll = |peer: &mut Client, id: &Value, expected: &[&str], transport: &dyn Fn(&mut Client, &str, Value) -> Value| {
        let stop = Instant::now() + Duration::from_secs(30);
        loop
        {
            let state = transport(peer, "job.status", envelope(json!({}), json!({"job_id":id})));
            if state["state"].as_str().is_some_and(|value| expected.contains(&value))
            {
                return state;
            }
            assert!(matches!(state["state"].as_str(), Some("queued" | "preparing" | "running" | "postprocessing" | "cancel_requested"))
                && Instant::now() < stop, "{state}");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let complete = poll(&mut client, &first["job_id"], &["completed"], &tool);
    assert_eq!(tool(&mut client, "job.submit", submit_call), first);
    let operation = &complete["events"].as_array().unwrap().last().unwrap()["operation_result"];
    let run: Uuid = serde_json::from_value(operation["artifact_id"].clone()).unwrap();
    let folder = path.join("runs").join(run.to_string());
    let network_bytes = fs::read(folder.join("network.json")).unwrap();
    let network: Value = serde_json::from_slice(&network_bytes).unwrap();
    assert_eq!(network["provenance"]["prepared_plan_id"], prepared_plan["prepared_plan_id"]);
    assert_eq!(network["provenance"]["prepared_plan_hash"], published["prepared_plan"]["content_hash"]);
    assert_eq!(operation["normalized_result"]["sha256"], format!("{:x}", Sha256::digest(&network_bytes)));
    assert_eq!(complete["artifacts"].as_array().unwrap().len(), 22);
    let select = |selection| envelope(context.clone(), json!({"artifact_id":run,"selection":selection}));
    let all_files = tool(&mut client, "result.open", select("all"));
    assert_eq!(all_files["files"].as_array().unwrap().len(), 22);
    assert_eq!(all_files["metadata"]["sample_count"], 31);
    assert_eq!(all_files["metadata"]["port_count"], 2);
    assert_eq!(all_files["prepared_plan_id"], prepared_plan["prepared_plan_id"]);
    let normalized = tool(&mut client, "result.open", select("normalized"));
    assert_eq!(normalized["files"].as_array().unwrap().len(), 1);
    assert_eq!(normalized["files"][0]["role"], "normalized_result");
    assert_eq!(normalized["files"][0]["sha256"], operation["normalized_result"]["sha256"]);
    let raw_files = tool(&mut client, "result.open", select("raw"));
    assert!(raw_files["files"].as_array().unwrap().iter().all(|file| file["role"].as_str().unwrap().starts_with("raw")));
    let samples_request = envelope(context.clone(), json!({"artifact_id":run}));
    let chart = tool(&mut client, "solver.samples", samples_request.clone());
    assert_eq!(chart["samples"].as_array().unwrap().len(), 31);
    assert_eq!(chart["snapshot"]["revision_id"], document["revision_id"]);
    let first = &chart["samples"][0];
    let gamma = &network["values_ri"][0][0][0];
    let [r, i] = [gamma[0].as_f64().unwrap(), gamma[1].as_f64().unwrap()];
    assert!((first["s11_db"].as_f64().unwrap() - 20.0 * r.hypot(i).log10()).abs() < 1e-12);
    assert!((first["impedance_real_ohm"].as_f64().unwrap() - 50.0 * (1.0 - r * r - i * i)
        / ((1.0 - r) * (1.0 - r) + i * i)).abs() < 1e-12);
    let source = json!({"kind":"solver","artifact_id":run});
    let described = tool(&mut client, "result.describe", envelope(context.clone(), json!({"source":source})));
    assert_eq!(described["source_document_role"], "calculation_snapshot");
    assert_eq!(described["source_revision"]["id"], document["revision_id"]);
    assert_eq!(described["pin"]["dataset_sha256"], tracewave_core::canonical_hash(&network).unwrap());
    let page_request = envelope(context.clone(), json!({"source":source,"pin":described["pin"],"row":1,"column":0,"offset":4,"limit":3}));
    let page = tool(&mut client, "result.page", page_request.clone());
    assert_eq!(page["page"]["next_offset"], 7);
    assert_eq!(page["page"]["total"], 31);
    for (index, sample) in page["page"]["samples"].as_array().unwrap().iter().enumerate()
    {
        let index = index + 4;
        assert_eq!(sample["index"], index);
        assert_eq!(sample["frequency_hz"], network["frequency_hz"][index]);
        assert_eq!(sample["real"], network["values_ri"][index][1][0][0]);
        assert_eq!(sample["imag"], network["values_ri"][index][1][0][1]);
        assert_eq!(sample["group_delay_ns_state"], "finite");
        assert_eq!(sample["sigma_max_state"], "quality_basis_unknown");
        assert_eq!(sample["vswr_state"], "not_applicable");
    }
    let marker = |frequency| envelope(context.clone(), json!({"source":source,"pin":described["pin"],"row":1,"column":0,
        "frequency_hz":frequency}));
    let found = tool(&mut client, "result.marker", marker(page["page"]["samples"][0]["frequency_hz"].as_f64().unwrap()));
    assert_eq!(found["point"], page["page"]["samples"][0]);
    let missing = tool(&mut client, "result.marker", marker(1_050_000_001.0));
    assert_eq!(missing["found"], false);
    assert_eq!(missing["reason"], "frequency_missing");
    let smith = tool(&mut client, "result.smith", envelope(context.clone(), json!({"source":source,"pin":described["pin"],
        "port":1,"chart":"admittance","offset":0,"limit":1})));
    assert_eq!(smith["next_offset"], 1);
    let point = &smith["points"][0];
    assert_eq!(point["gamma_ri"], network["values_ri"][0][1][1]);
    assert_eq!(point["z0_ohm"], json!([75.0, 0.0]));
    assert_eq!(point["smith_valid"], true);
    assert_eq!(point["normalized_admittance_state"], "finite");
    let gamma = &point["gamma_ri"];
    let real = gamma[0].as_f64().unwrap();
    let imag = gamma[1].as_f64().unwrap();
    let squared = (1.0 + real).powi(2) + imag.powi(2);
    let conductance = (1.0 - real * real - imag * imag) / (75.0 * squared);
    let susceptance = -2.0 * imag / (75.0 * squared);
    assert!((point["input_admittance_siemens_ri"][0].as_f64().unwrap() - conductance).abs() < 1e-13);
    assert!((point["input_admittance_siemens_ri"][1].as_f64().unwrap() - susceptance).abs() < 1e-13);
    for (index, reference) in xml.iter().enumerate()
    {
        assert_eq!(fs::read(folder.join(format!("excitation-{}/pcb.xml", index + 1))).unwrap(), *reference);
    }
    let second = tool(&mut client, "job.submit", change("공개 실행 취소 대상", submit.clone()));
    let running = poll(&mut client, &second["job_id"], &["running"], &tool);
    assert_eq!(running["native_worker_attached"], true);
    let pid = running["events"].as_array().unwrap().iter().find_map(|event| event["process_id"].as_u64()).unwrap() as u32;
    #[cfg(windows)]
    let process = solver_process_handle(pid);
    let cancel = |key| json!({"contract_version":"rfad.api/2.0","context":{},"request_key_epoch":epoch,"request_key":key,
        "input":{"job_id":second["job_id"],"reason":"FDTD 자식 종료 대조"}});
    let cancelled_ack = tool(&mut client, "job.cancel", cancel("공개 해석 취소 키"));
    assert_eq!(cancelled_ack["state"], "cancel_requested");
    let cancelled = poll(&mut client, &second["job_id"], &["cancelled"], &tool);
    let stopped = cancelled["events"].as_array().unwrap().last().unwrap();
    assert_eq!(stopped["termination_confirmed"], true);
    assert_eq!(stopped["native_process"]["native_process_id"], pid);
    #[cfg(windows)]
    assert_solver_process_exited(&process);
    assert_eq!(fs::read_dir(path.join("runs")).unwrap().count(), 1);
    assert_eq!(fs::read(folder.join("network.json")).unwrap(), network_bytes);
    drop(client);
    let plan_file = path.join(plan_ref["artifact"]["uri"].as_str().unwrap());
    let mut damaged = original_plan.clone();
    damaged[0] ^= 1;
    fs::write(&plan_file, damaged).unwrap();
    let mut client = Client::start("serve", path);
    let failed = client.call(rpc("solver.prepare", change("내용이 변조된 계획", native_input.clone())));
    assert_eq!(failed["error"]["data"]["domain_code"], "E_HASH");
    assert_eq!(client.call(rpc("job.cancel", cancel("공개 해석 취소 키")))["result"], cancelled_ack);
    let edited = client.call(rpc("canvas.apply", change("과거 결과를 표시하면서 원본 편집", json!({
        "expected_revision":document["revision_id"],"command_id":Uuid::new_v4(),"operation":"translate",
        "values":{"id":Uuid::from_u128(89),"dx_mm":1,"dy_mm":0},
    }))));
    assert!(edited["result"]["new_revision"].is_string(), "{edited}");
    assert_ne!(edited["result"]["new_revision"], chart["snapshot"]["revision_id"]);
    assert_eq!(client.call(rpc("solver.samples", samples_request))["result"], chart);
    assert_eq!(client.call(rpc("result.page", page_request))["result"], page);
    let latest = client.call(rpc("solver.latest", envelope(context.clone(), json!({}))));
    assert_eq!(latest["result"]["result"]["artifact_id"], json!(run));
    let missing = client.call(rpc("result.open", envelope(context.clone(), json!({"artifact_id":Uuid::new_v4()}))));
    assert_eq!(missing["error"]["data"]["domain_code"], "E_MISSING_ARTIFACT");
    let native_log = folder.join("excitation-1/native.log");
    let raw = fs::read(&native_log).unwrap();
    let mut bad = raw.clone();
    bad[0] ^= 1;
    fs::write(&native_log, bad).unwrap();
    assert_eq!(client.call(rpc("result.open", select("raw")))["error"]["data"]["domain_code"], "E_HASH");
    assert_eq!(client.call(rpc("result.open", select("normalized")))["result"], normalized);
    fs::write(native_log, raw).unwrap();
    assert_eq!(client.call(rpc("result.open", select("all")))["result"], all_files);
    assert_eq!(read_artifact(&report["native_input"][0]), xml[0]);
    fs::write(plan_file, original_plan).unwrap();
    let independent = client.call(rpc("solver.prepare", change("별도 봉인 준비 계획", native_input)));
    let independent = open(&mut client, &independent["result"]);
    drop(client);

    let mut client = Client::start_with_environment("serve", path, None, &["TRACEWAVE_OPENEMS"]);
    let capabilities = client.call(rpc("capabilities.get", envelope(json!({}), json!({}))));
    assert_eq!(capabilities["result"]["solver_profile"]["runtime_configured"], false);
    assert_eq!(capabilities["result"]["solver_profile"]["execution_modes"], json!(["solve_and_postprocess", "postprocess_only"]));
    let mut reprocess = submit.clone();
    reprocess["task_plan"]["execution_mode"] = json!("postprocess_only");
    reprocess["task_plan"]["raw_result_id"] = json!(run);
    let mut unregistered = reprocess.clone();
    unregistered["task_plan"]["raw_result_id"] = json!(Uuid::new_v4());
    let failure = client.call(rpc("job.submit", change("등록하지 않은 원시 결과", unregistered)));
    assert_eq!(failure["error"]["data"]["domain_code"], "E_MISSING_ARTIFACT");
    let mut unrelated = reprocess.clone();
    unrelated["task_plan"]["prepared_plan"] = json!({
        "prepared_plan_id":independent["prepared_plan"]["prepared_plan_id"],
        "content_hash":independent["prepared_plan"]["content_hash"],
    });
    let failure = client.call(rpc("job.submit", change("별도 준비 계획에 원시 결과 지정", unrelated)));
    assert_eq!(failure["error"]["data"]["domain_code"], "E_MISSING_ARTIFACT");
    let request = |peer: &mut Client, method: &str, params: Value| {
        let response = peer.call(rpc(method, params));
        assert!(response.get("error").is_none(), "{response}");
        response["result"].clone()
    };
    let waveform = folder.join("excitation-2/port_ut_2");
    let original_wave = fs::read(&waveform).unwrap();
    let mut damaged = original_wave.clone();
    damaged[0] ^= 1;
    fs::write(&waveform, damaged).unwrap();
    let job = request(&mut client, "job.submit", change("원시 파형 변조 후처리", reprocess.clone()));
    let failed = poll(&mut client, &job["job_id"], &["failed"], &request);
    assert_eq!(failed["events"].as_array().unwrap().last().unwrap()["error"]["code"], "E_HASH");
    assert_eq!(fs::read_dir(path.join("runs")).unwrap().count(), 1);
    assert_eq!(request(&mut client, "solver.latest", envelope(context.clone(), json!({})))["result"]["artifact_id"], json!(run));
    fs::write(&waveform, &original_wave).unwrap();

    let reprocess = change("원래 파형으로 후처리", reprocess);
    let post_ack = request(&mut client, "job.submit", reprocess.clone());
    let post = poll(&mut client, &post_ack["job_id"], &["completed"], &request);
    assert_eq!(post["artifacts"].as_array().unwrap().len(), 22);
    assert!(post.get("native_worker_attached").is_none());
    let events = post["events"].as_array().unwrap();
    assert!(events.iter().all(|event| event.get("process_id").is_none() && event["state"] != "running"));
    let result = &events.last().unwrap()["operation_result"];
    let new_folder = path.join("runs").join(result["artifact_id"].as_str().unwrap());
    assert_ne!(result["artifact_id"], json!(run));
    assert_eq!(result["snapshot"], operation["snapshot"]);
    let derived: Value = serde_json::from_slice(&fs::read(new_folder.join("network.json")).unwrap()).unwrap();
    assert_eq!(derived["values_ri"], network["values_ri"]);
    assert_eq!(derived["provenance"]["raw_result_id"], json!(run));
    assert_eq!(derived["provenance"]["execution_mode"], "postprocess_only");
    assert_eq!(derived["provenance"]["engine_sha256"], network["provenance"]["engine_sha256"]);
    assert_eq!(fs::read(new_folder.join("network.s2p")).unwrap(), fs::read(folder.join("network.s2p")).unwrap());
    assert_eq!(fs::read(new_folder.join("excitation-2/port_ut_2")).unwrap(), original_wave);
    assert_eq!(fs::read(folder.join("network.json")).unwrap(), network_bytes);
    assert_eq!(request(&mut client, "solver.latest", envelope(context.clone(), json!({})))["result"], *result);
    let new_source = json!({"kind":"solver","artifact_id":result["artifact_id"]});
    let new_pin = request(&mut client, "result.describe", envelope(context.clone(), json!({"source":new_source})))["pin"].clone();
    let original = json!({"source":source,"pin":described["pin"]});
    let derived = json!({"source":new_source,"pin":new_pin});
    let comparison = |order: Value| envelope(context.clone(), json!({"left":original,"right":derived,"row":1,"column":0,
        "right_port_order":order,"frequency_policy":"exact_only","offset":0,"limit":31}));
    let compared = request(&mut client, "result.compare", comparison(json!([0, 1])));
    assert_eq!(compared["points"].as_array().unwrap().len(), 31);
    assert!(compared["points"].as_array().unwrap().iter().all(|sample| sample["status"] == "comparable" && sample["difference_ri"] == json!([0.0, 0.0])));
    assert_eq!(compared["physical_comparability"]["status"], "not_established");
    let reversed = request(&mut client, "result.compare", comparison(json!([1, 0])));
    assert_eq!(reversed["math_comparability"]["reasons"], json!(["reference_planes_unknown_or_mismatch"]));
    assert!(reversed["points"].as_array().unwrap().iter().all(|sample| sample["difference_ri"].is_null()));
    let conditions = request(&mut client, "result.conditions", envelope(context.clone(), json!({"left":original,"right":derived,"offset":7,"limit":2})));
    assert_eq!(conditions["items"][1]["left_display"], "50 ohm; 75 ohm");
    assert_eq!(conditions["items"][1]["difference"], "equal");
    assert_eq!(conditions["next_offset"], 9);
    drop(client);
    let mut client = Client::start_with_environment("mcp", path, None, &["TRACEWAVE_OPENEMS"]);
    client.call(rpc("initialize", json!({"protocolVersion":"2025-11-25"})));
    client.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    assert_eq!(tool(&mut client, "job.submit", reprocess), post_ack);
    assert_eq!(fs::read_dir(path.join("runs")).unwrap().count(), 2);
    println!("원시 결과 {}의 후처리 {}에서 독립 게시, openEMS 프로세스 없음, 124개 복소 값과 Touchstone 일치", run, result["artifact_id"]);
    println!("공개 openEMS PID {pid} 종료, 회수 {} ms, 고정 입력 및 이전 복소 산출물 유지", stopped["native_process"]["native_reap_ms"]);
    println!("이전 결과 {}에서 31개 S11, 1 GHz {} dB, 파일 22개와 SHA-256 일치", run, chart["samples"][0]["s11_db"]);
    (xml, report["mesh_statistics"]["cells"].as_u64().unwrap(), run)
}

#[cfg(windows)]
fn solver_process_handle(pid: u32) -> std::os::windows::io::OwnedHandle
{
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};
    let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
    assert!(!handle.is_null());
    unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(handle) }
}

#[cfg(windows)]
fn assert_solver_process_exited(process: &std::os::windows::io::OwnedHandle)
{
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
    use windows_sys::Win32::System::Threading::WaitForSingleObject;
    assert_eq!(unsafe { WaitForSingleObject(process.as_raw_handle(), 3000) }, WAIT_OBJECT_0);
}

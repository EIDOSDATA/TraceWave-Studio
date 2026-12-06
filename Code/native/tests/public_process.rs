//! @brief 공개 JSON-RPC와 MCP가 같은 저장 영수증을 프로세스 사이에서 돌려주는지 확인한다.

use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use tracewave_core::Project;
use uuid::Uuid;

mod support;
use support::{Client, rpc};

#[test]
#[ignore = "실제 OCCT 작업자 실행 파일이 필요합니다."]
fn native_physical_step_preview_applies_once_across_processes()
{
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use sha2::{Digest, Sha256};

    let worker = std::env::var_os("TRACEWAVE_CAD_WORKER").unwrap();
    let folder = tempfile::tempdir().unwrap();
    let mut original = serde_json::from_slice::<Value>(include_bytes!("fixtures/initial.json")).unwrap();
    let quantity = |value_si| json!({"value_si":value_si,"dimension":"length","display_unit":"mm",
        "status":"user_entered","source_refs":[]});
    original["stackup"][0]["thickness"] = quantity(0.000035);
    original["stackup"][0]["z_min"] = quantity(0.);
    let path = folder.path().join("물리 원본 편집");
    let project = Project::create(&path, &original).unwrap();
    let initial = project.head();
    let context = json!({"project_id":project.id()});
    let manifest = project.build_cad(Path::new(&worker)).unwrap();
    let raw = fs::read(manifest.with_file_name("model.step")).unwrap();
    let digest = format!("{:x}", Sha256::digest(&raw));
    let encoded = STANDARD.encode(raw);
    let chunks = encoded.as_bytes().chunks(4096).map(|chunk| std::str::from_utf8(chunk).unwrap()).collect::<Vec<_>>();
    drop(project);

    let mut client = Client::start("serve", &path);
    let read = |context, input| json!({"contract_version":"rfad.api/2.0","context":context,"input":input});
    let capability = client.call(rpc("capabilities.get", read(json!({}), json!({}))));
    let epoch = &capability["result"]["idempotency_policy"]["request_key_epoch"];
    let envelope = |input, key| json!({"contract_version":"rfad.api/2.0","context":context,
        "input":input,"request_key":key,"request_key_epoch":epoch});
    let scenario = client.call(rpc("physical.setup.apply", envelope(json!({
        "expected_revision":initial,"command_id":Uuid::new_v4(),"section":"scenario","record_id":null,
        "operation":"set","changes":{"name":"설치 시나리오"},"reason":"STEP 배치","step_token":null,
    }), "설치 시나리오 추가")));
    assert!(scenario["result"]["record_id"].is_string(), "{scenario}");
    let revision = &scenario["result"]["new_revision"];
    let preview = client.call(rpc("physical.step.preview", read(context.clone(), json!({
        "expected_revision":revision,"name":"봉인 원본.step","chunks":chunks,
    }))));
    assert_eq!(preview["result"]["sha256"], digest, "{preview}");
    assert_eq!(preview["result"]["shape"], "single_solid");
    let edit = envelope(json!({
        "expected_revision":revision,"command_id":Uuid::new_v4(),"section":"part","record_id":null,
        "operation":"set","changes":{"name":"검토 승인","kind":"step","x":"15","y":"0","z":"0","yaw":"0",
            "scenario_id":scenario["result"]["record_id"]},
        "reason":"확인한 원본을 고정","step_token":preview["result"]["preview_token"],
    }), "원본 승인");
    let accepted = client.call(rpc("physical.setup.apply", edit.clone()));
    assert!(accepted["result"]["record_id"].is_string(), "{accepted}");
    assert_eq!(client.call(rpc("physical.setup.apply", edit.clone())), accepted);
    drop(client);

    let mut client = Client::start("serve", &path);
    assert_eq!(client.call(rpc("physical.setup.apply", edit)), accepted);
    let saved_source = client.call(rpc("physical.step.preview", read(context, json!({
        "expected_revision":accepted["result"]["new_revision"],"record_id":accepted["result"]["record_id"],
    }))));
    assert_eq!(saved_source["result"]["sha256"], digest, "{saved_source}");
    assert_eq!(saved_source["result"]["preview_token"], Value::Null);
    drop(client);
    let reopened = Project::open(&path).unwrap();
    assert_eq!(reopened.read_revision(initial).unwrap(), original);
    assert_eq!(json!(reopened.head()), accepted["result"]["new_revision"]);
}

#[cfg(windows)]
#[test]
#[ignore = "공개 RC10 설계 원본과 Windows OCCT 작업자가 필요합니다."]
fn native_cad_public_cancel_reaps_process_and_keeps_previous_result()
{
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};

    let evidence = std::env::var_os("TRACEWAVE_RC10_CAD_EVIDENCE").unwrap();
    let initial = fs::read(Path::new(&evidence).join("initial.json")).unwrap();
    let mut document: Value = serde_json::from_slice(&initial).unwrap();
    let originals = document["geometry"].as_array().unwrap().clone();
    let mut geometry = Vec::new();
    for (layer, original) in originals.iter().enumerate()
    {
        for index in 0..24
        {
            let mut row = original.clone();
            row["id"] = json!(Uuid::new_v4());
            for point in ["start", "end"]
            {
                row[point][1]["value_si"] = json!((2.0 + index as f64 * 1.4 + layer as f64 * 0.2) / 1000.0);
            }
            geometry.push(row);
        }
    }
    document["geometry"] = json!(geometry);
    let directory = tempfile::tempdir().unwrap();
    let workspace = directory.path().join("작업 영역");
    let folders = workspace.join("projects");
    fs::create_dir_all(&folders).unwrap();
    let path = folders.join("공개 OCCT 작업");
    let project = Project::create(&path, &document).unwrap();
    let (id, revision) = (project.id(), project.head());
    drop(project);
    let mut other: Value = serde_json::from_slice(&initial).unwrap();
    other["project_id"] = json!(Uuid::new_v4());
    other["revision_id"] = json!(Uuid::new_v4());
    drop(Project::create(&folders.join("다른 설계"), &other).unwrap());
    let mut peer = Client::start("serve-workspace", &workspace);
    let read = |context, input| json!({"contract_version":"rfad.api/2.0","context":context,"input":input});
    let context = json!({"project_id":id});
    let capability = peer.call(rpc("capabilities.get", read(json!({}), json!({}))));
    assert_eq!(capability["result"]["cad_profile"]["runtime_configured"], true);
    let epoch = capability["result"]["idempotency_policy"]["request_key_epoch"].clone();
    let envelope = |context, body, key| json!({
        "contract_version":"rfad.api/2.0","context":context,"input":body,"request_key":key,"request_key_epoch":epoch,
    });
    let status = |peer: &mut Client, job: &Value| {
        let response = peer.call(rpc("job.status", read(json!({}), json!({"job_id":job}))));
        assert!(response.get("result").is_some(), "{response}");
        response["result"].clone()
    };
    let wait = |peer: &mut Client, job: &Value| {
        let end = Instant::now() + Duration::from_secs(55);
        loop
        {
            let row = status(peer, job);
            if !matches!(row["state"].as_str(), Some("queued" | "running" | "cancel_requested"))
            {
                return row;
            }
            assert!(Instant::now() < end, "{row}");
            std::thread::sleep(Duration::from_millis(15));
        }
    };
    let snap = peer.call(rpc("snapshot.create", envelope(context.clone(), json!({"expected_revision":revision}), "고정 원본")));
    let snap = wait(&mut peer, &snap["result"]["job_id"]);
    assert_eq!(snap["state"], "completed");
    let snapshot = &snap["events"][2]["operation_result"];
    let input = json!({"projection_kind":"brep","profile":"rfad.step.mechanical/0.1",
        "snapshot":{"snapshot_id":snapshot["snapshot_id"],"content_hash":snapshot["content_hash"]}});
    let geometry_job = |peer: &mut Client, key| {
        let reply = peer.call(rpc("geometry.build", envelope(context.clone(), input.clone(), key)));
        assert_eq!(reply["result"]["state"], "queued", "{reply}");
        reply["result"]["job_id"].clone()
    };
    let first_id = geometry_job(&mut peer, "공개 CAD 최초 실행");
    let first = wait(&mut peer, &first_id);
    assert_eq!(first["state"], "completed", "{first}");
    let outcome = &first["events"][2]["operation_result"];
    assert_eq!(outcome["body_count"], 49);
    assert_eq!(outcome["solid_count"], 49);
    assert!(outcome["step_schema"].as_str().unwrap().starts_with("AP242_MANAGED_MODEL_BASED_3D_ENGINEERING"));
    let published = outcome["artifacts"].as_array().unwrap().iter().map(|artifact| {
        let path = path.join(artifact["uri"].as_str().unwrap());
        let bytes = fs::read(&path).unwrap();
        (path, bytes)
    }).collect::<Vec<_>>();
    let latest = || rpc("cad.latest", read(context.clone(), json!({})));
    assert_eq!(peer.call(latest())["result"]["job_id"], first_id);

    let running_process = |peer: &mut Client, job: &Value| {
        let row = status(peer, job);
        assert_eq!(row["state"], "running", "{row}");
        let pid = row["events"][1]["process_id"].as_u64().unwrap() as u32;
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        assert!(!handle.is_null());
        (pid, unsafe { OwnedHandle::from_raw_handle(handle) })
    };
    let second_id = geometry_job(&mut peer, "실행 중 공개 취소");
    let (pid, handle) = running_process(&mut peer, &second_id);
    let selected = peer.call(rpc("project.open", envelope(json!({}),
        json!({"path":"projects/다른 설계","open_mode":"open","result_mode":"summary"}), "실행 중 프로젝트 전환")));
    assert_eq!(selected["result"]["state"], "queued");
    let cancel = envelope(json!({}), json!({"job_id":second_id,"reason":"실행 중 종료 확인"}), "CAD 취소 키");
    let acknowledgement = peer.call(rpc("job.cancel", cancel.clone()));
    assert_eq!(acknowledgement["result"]["state"], "cancel_requested");
    let stopped = wait(&mut peer, &second_id);
    assert_eq!(stopped["state"], "cancelled");
    let evidence = &stopped["events"][3]["native_process"];
    assert_eq!(evidence["native_process_id"], pid);
    assert_eq!(evidence["process_reaped"], true);
    assert_eq!(evidence["termination_requested"], true);
    assert_eq!(stopped["events"][3]["termination_confirmed"], true);
    assert!(stopped["events"][3]["native_reap_ms"].as_f64().unwrap() >= 0.0);
    assert_eq!(unsafe { WaitForSingleObject(handle.as_raw_handle(), 3000) }, WAIT_OBJECT_0);
    assert_eq!(peer.call(rpc("job.cancel", cancel.clone())), acknowledgement);
    assert_eq!(peer.call(latest())["result"]["job_id"], first_id);

    let third_id = geometry_job(&mut peer, "호스트 중단 증명");
    let (orphan, handle) = running_process(&mut peer, &third_id);
    drop(peer);
    assert_eq!(unsafe { WaitForSingleObject(handle.as_raw_handle(), 3000) }, WAIT_OBJECT_0);
    let mut peer = Client::start("serve-workspace", &workspace);
    let interrupted = wait(&mut peer, &third_id);
    assert_eq!(interrupted["state"], "interrupted", "{interrupted}");
    assert_eq!(peer.call(latest())["result"]["job_id"], first_id);
    for (file, expected) in &published
    {
        assert_eq!(fs::read(file).unwrap(), *expected);
    }
    let run_folder = published[0].0.parent().unwrap().parent().unwrap();
    assert_eq!(fs::read_dir(run_folder).unwrap().count(), 1);
    let retried_id = geometry_job(&mut peer, "종료 뒤 재실행");
    let retried = wait(&mut peer, &retried_id);
    assert_eq!(retried["state"], "completed", "{retried}");
    assert_eq!(peer.call(latest())["result"]["job_id"], retried_id);
    let step = json!({"snapshot":input["snapshot"],"profile":input["profile"],"format":"step"});
    let preview = peer.call(rpc("export.preview", envelope(context.clone(), step.clone(), "STEP 포함 검토")));
    let preview = wait(&mut peer, &preview["result"]["job_id"]);
    assert_eq!(preview["state"], "completed", "{preview}");
    assert_eq!(preview["events"][2]["operation_result"]["status"], "preview_only");
    assert_eq!(preview["events"][2]["operation_result"]["shape_count"], 48);
    assert_eq!(peer.call(latest())["result"]["job_id"], retried_id);
    let export = peer.call(rpc("export.build", envelope(context.clone(), step, "같은 원본 STEP 발행")));
    let export_id = &export["result"]["job_id"];
    let export = wait(&mut peer, export_id);
    assert_eq!(export["state"], "completed", "{export}");
    assert_eq!(export["events"][2]["operation_result"]["projection_purpose"], "step");
    let cad_latest = peer.call(latest());
    assert_eq!(cad_latest["result"]["job_id"], *export_id);
    assert_eq!(cad_latest["result"]["view_result"], retried["events"][2]["operation_result"]);
    let exports = export["artifacts"].as_array().unwrap();
    let step_ref = exports.iter().find(|item| item["role"] == "step").unwrap();
    let manifest = exports.iter().find(|item| item["role"] == "manifest").unwrap();
    let reference = json!({"job_id":export_id,"manifest_sha256":manifest["sha256"]});
    let step_path = path.join(step_ref["uri"].as_str().unwrap());
    let original_step = fs::read(&step_path).unwrap();
    let verification = peer.call(rpc("export.verify",envelope(context.clone(),reference.clone(),"독립 STEP reader")));
    assert_eq!(verification["result"]["state"],"queued","{verification}");
    let evidence = wait(&mut peer,&verification["result"]["job_id"]);
    assert_eq!(evidence["state"],"completed","{evidence}");
    let result = &evidence["events"][2]["operation_result"];
    assert_eq!(result["verification"]["status"],"passed_same_kernel");
    assert_eq!(result["solid_count"],49);
    assert_eq!(result["artifacts"].as_array().unwrap().len(),2);
    assert_eq!(peer.call(latest()),cad_latest);
    assert_eq!(fs::read(&step_path).unwrap(),original_step);
    let mut altered = original_step.clone();
    altered[0] ^= 1;
    fs::write(&step_path,altered).unwrap();
    let refusal = peer.call(rpc("export.verify",envelope(context.clone(),reference,"달라진 STEP 거절")));
    assert_eq!(refusal["error"]["data"]["domain_code"],"E_HASH");
    fs::write(&step_path,original_step).unwrap();
    drop(peer);

    let mut peer = Client::start("mcp-workspace", &workspace);
    peer.call(rpc("initialize", json!({"protocolVersion":"2025-11-25"})));
    peer.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    let cancel = json!({"context":cancel["context"],"input":cancel["input"],
        "request_key":cancel["request_key"],"request_key_epoch":cancel["request_key_epoch"]});
    let repeated = peer.call(rpc("tools/call", json!({"name":"job.cancel","arguments":cancel})));
    assert_eq!(repeated["result"]["structuredContent"], acknowledgement["result"]);
    let reopened = peer.call(rpc("tools/call", json!({"name":"cad.latest","arguments":{"context":context,"input":{}}})));
    assert_eq!(reopened["result"]["structuredContent"], cad_latest["result"]);
    println!("OCCT 몸체 49개, 공개 취소 PID {pid}, 회수 {} ms, 호스트 비정상 종료 PID {orphan}, 두 자식 종료 및 이전 산출물 해시 보존",
        stopped["events"][3]["native_reap_ms"]);
}

#[test]
fn catalog_queries_preserve_read_only_sources_and_revision_across_processes()
{
    use sha2::{Digest, Sha256};

    let temporary = tempfile::tempdir().unwrap();
    let path = temporary.path().join("출처 검수");
    let initial: Value = serde_json::from_slice(include_bytes!("fixtures/initial.json")).unwrap();
    drop(Project::create(&path, &initial).unwrap());
    let database = temporary.path().join("저장 카탈로그.sqlite");
    let connection = rusqlite::Connection::open(&database).unwrap();
    connection.execute_batch(include_str!("../src/catalog/schema.sql")).unwrap();
    let counts = json!({"observations":0,"sources":1,"products":0,"stackups":0,
        "native_templates":0,"native_components":0,"native_evidence":0});
    for (key, value) in [
        ("schema", json!("rfad.catalog/0.1")), ("import_version", json!("rfad.catalog.import/1")),
        ("catalog_id", json!("catalog:fixture")), ("counts", counts.clone()),
    ]
    {
        connection.execute("INSERT INTO meta VALUES (?,?)", (key, value.to_string())).unwrap();
    }
    let original = r#"{"title":"출처 %_ 😀","source":"사용자 제공"}"#;
    let digest = format!("{:x}", Sha256::digest(original.as_bytes()));
    connection.execute("INSERT INTO sources VALUES (?,?,?,?,?,1,?,?)",
        ("source:fixture", "검수 발행자", "출처 %_ 😀", "https://example.org/source", "자료/문서.pdf", original, &digest)).unwrap();
    drop(connection);
    let sealed = fs::read(&database).unwrap();
    let mut client = Client::start_with_catalog("serve", &path, Some(&database));
    let envelope = |input| json!({"contract_version":"rfad.api/2.0","context":{},"input":input});
    let status = client.call(rpc("catalog.status", envelope(json!({}))));
    assert_eq!(status["result"]["counts"], counts);
    let page = client.call(rpc("catalog.search", envelope(json!({
        "entity":"sources","query":"%_","filters":{"local_available":true},
    }))));
    assert_eq!(page["result"]["items"][0]["raw_sha256"], digest);
    let changed = client.call(rpc("catalog.search", envelope(json!({
        "entity":"sources","offset":1,"catalog_id":"catalog:other",
    }))));
    assert_eq!(changed["error"]["data"]["domain_code"], "E_CONFLICT");
    let request = envelope(json!({"entity":"sources","id":"source:fixture","raw_limit":18}));
    let piece = client.call(rpc("catalog.get", request.clone()));
    let first = &piece["result"]["raw"];
    assert_eq!(first["next_offset"], 18);
    drop(client);

    let mut client = Client::start_with_catalog("mcp", &path, Some(&database));
    client.call(rpc("initialize", json!({"protocolVersion":"2025-11-25"})));
    client.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    let same = client.call(rpc("tools/call", json!({
        "name":"catalog.get","arguments":{"context":{},"input":request["input"]},
    })));
    assert_eq!(same["result"]["structuredContent"], piece["result"]);
    let remainder = client.call(rpc("tools/call", json!({"name":"catalog.get","arguments":{"context":{},"input":{
        "entity":"sources","id":"source:fixture","raw_offset":18,"catalog_id":"catalog:fixture",
    }}})));
    let last = &remainder["result"]["structuredContent"]["raw"];
    assert_eq!(last["complete"], true);
    assert_eq!(format!("{}{}", first["text"].as_str().unwrap(), last["text"].as_str().unwrap()), original);
    drop(client);
    assert_eq!(fs::read(&database).unwrap(), sealed);
}

#[test]
fn public_transports_share_the_persisted_receipt()
{
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("공개 API 대조");
    let initial: Value = serde_json::from_slice(include_bytes!("fixtures/initial.json")).unwrap();
    let project = Project::create(&path, &initial).unwrap();
    let (project_id, initial_id) = (project.id(), project.head());
    drop(project);

    let mut rpc_client = Client::start("serve", &path);
    let capability = rpc_client.call(rpc("capabilities.get", json!({
        "contract_version":"rfad.api/2.0","context":{},"input":{},
    })));
    assert_eq!(capability["result"]["methods"]["canvas.apply"]["status"], "implemented");
    let arguments = json!({
        "context":{"project_id":project_id},
        "input":{"expected_revision":initial_id,"command_id":Uuid::new_v4(),"operation":"translate",
            "values":{"id":Uuid::from_u128(3),"dx_mm":1,"dy_mm":0}},
        "request_key":"한글 키 비교",
        "request_key_epoch":capability["result"]["idempotency_policy"]["request_key_epoch"],
    });
    let mut params = arguments.clone();
    params["contract_version"] = json!("rfad.api/2.0");
    let no_id = json!({"jsonrpc":"2.0","method":"canvas.apply","params":params});
    rpc_client.send(&no_id);
    let batch = rpc_client.call(json!([rpc("canvas.apply", params.clone())]));
    assert_eq!(batch["error"]["data"]["domain_code"], "E_UNSUPPORTED");
    let result = rpc_client.call(rpc("canvas.apply", params.clone()));
    assert_eq!(result["id"], "검증 요청");
    assert_eq!(result["result"]["history"]["undo_count"], 1);
    assert_eq!(result["result"]["changed_ids"], json!([Uuid::from_u128(3)]));
    let mut edited = params;
    edited["input"]["values"]["dx_mm"] = json!(1.0);
    assert_eq!(rpc_client.call(rpc("canvas.apply", edited))["error"]["data"]["domain_code"], "E_CONFLICT");
    drop(rpc_client);

    let mut mcp = Client::start("mcp", &path);
    let proto = mcp.call(rpc("initialize", json!({"protocolVersion":"2025-11-25"})));
    assert_eq!(proto["result"]["protocolVersion"], "2025-11-25");
    mcp.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    let tools = mcp.call(rpc("tools/list", json!({})));
    assert!(tools["result"]["tools"].as_array().unwrap().iter().any(|tool| tool["name"] == "job.cancel"));
    let response = mcp.call(rpc("tools/call", json!({"name":"canvas.apply","arguments":arguments})));
    assert_eq!(response["result"]["isError"], false);
    assert_eq!(response["result"]["structuredContent"], result["result"]);
    drop(mcp);

    let project = Project::open(&path).unwrap();
    assert_eq!(project.saved_revision(), initial_id);
    assert_eq!(project.head().to_string(), result["result"]["new_revision"].as_str().unwrap());
    assert_eq!(project.board_drawing(project.head()).unwrap().conductors[0].end_mm, [11.0, 2.0]);
    assert_eq!(project.history_status().undo_count, 1);
}

/// @brief 데스크톱 목표 생성 재전송과 저장 영수증의 공개 조회를 같은 원본에서 검증한다.
#[test]
fn desktop_target_creation_keeps_one_command_across_reopen_and_public_reads()
{
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("원문 프리셋 생성 영수증");
    let original: Value = serde_json::from_slice(include_bytes!("fixtures/initial.json")).unwrap();
    let mut project = Project::create(&path, &original).unwrap();
    let initial = project.head();
    let project_id = project.id();
    let command = Uuid::new_v4();
    let reason = "LoRa 채널 원문 대조";
    let preset = Some("lorawan-eu868/0.1");
    let values = json!({});
    let receipt = project.create_desktop_target(initial, command, preset, &values, reason).unwrap();
    assert_eq!(project.create_desktop_target(initial, command, preset, &values, reason).unwrap(), receipt);
    assert!(project.create_desktop_target(initial, command, preset, &values, "다른 변경 사유").is_err());
    assert_eq!(project.saved_revision(), initial);
    let pending = project.head();
    let original_targets = original["targets"].as_array().map_or(0, Vec::len);
    assert_eq!(project.read_revision(pending).unwrap()["targets"].as_array().unwrap().len(), original_targets + 1);
    project.save(pending).unwrap();
    drop(project);

    let mut project = Project::open(&path).unwrap();
    assert_eq!(project.create_desktop_target(initial, command, preset, &values, reason).unwrap(), receipt);
    assert_eq!(project.read_revision(initial).unwrap(), original);
    assert_eq!(project.saved_revision(), pending);
    assert_eq!(project.history_status().undo_count, 1);
    drop(project);

    let arguments = json!({"context":{"project_id":project_id},"input":{"command_id":command}});
    let mut params = arguments.clone();
    params["contract_version"] = json!("rfad.api/2.0");
    let mut json_rpc = Client::start("serve", &path);
    let response = json_rpc.call(rpc("target.editor.receipt", params));
    let recorded = &response["result"];
    assert_eq!(recorded["applied"], true, "{response}");
    assert_eq!(recorded["target_id"], receipt["target_id"]);
    assert_eq!(recorded["new_revision"], receipt["new_revision"]);
    assert_eq!(recorded["reason"], reason);
    drop(json_rpc);

    let mut mcp = Client::start("mcp", &path);
    mcp.call(rpc("initialize", json!({"protocolVersion":"2025-11-25"})));
    mcp.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    let result = mcp.call(rpc("tools/call", json!({"name":"target.editor.receipt","arguments":arguments})));
    assert_eq!(result["result"]["isError"], false, "{result}");
    assert_eq!(result["result"]["structuredContent"], *recorded);
}

#[test]
fn file_jobs_keep_ack_cursor_and_snapshot_across_restart()
{
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("공개 저장 작업");
    let initial: Value = serde_json::from_slice(include_bytes!("fixtures/initial.json")).unwrap();
    let mut project = Project::create(&path, &initial).unwrap();
    let initial_id = project.head();
    let project_id = project.id();
    let moved = project.move_conductor(&tracewave_core::MoveRequest {
        expected_revision: initial_id, request_key: Uuid::new_v4(), command_id: Uuid::new_v4(),
        geometry_id: Uuid::from_u128(3), dx_mm: 1.0, dy_mm: 0.0,
    }).unwrap().new_revision;
    drop(project);
    let mut client = Client::start("serve", &path);
    let capability = client.call(rpc("capabilities.get", json!({"contract_version":"rfad.api/2.0","context":{},"input":{}})));
    let epoch = &capability["result"]["idempotency_policy"]["request_key_epoch"];
    let project_path = &capability["result"]["project_path"];
    let job_request = |key: &str, context: Value, data: Value| json!({
        "contract_version":"rfad.api/2.0","request_key":key,"request_key_epoch":epoch,
        "context":context, "input":data,
    });
    let context = json!({"project_id":project_id});
    let save = rpc("project.save", job_request("저장", context.clone(), json!({"expected_revision":moved})));
    let queued = client.call(save.clone());
    assert_eq!(queued["result"]["state"], "queued");
    let status = |ack: &Value, cursor: usize| rpc("job.status", json!({
        "contract_version":"rfad.api/2.0","context":{},
        "input":{"job_id":ack["result"]["job_id"],"cursor":cursor},
    }));
    let completion = client.call(status(&queued, 0));
    let events = completion["result"]["events"].as_array().unwrap();
    assert_eq!(events.iter().map(|event| event["state"].as_str().unwrap()).collect::<Vec<_>>(),
        ["queued", "running", "completed"]);
    assert_eq!(events[2]["operation_result"]["saved_revision"], json!(moved));
    let cancel = rpc("job.cancel", job_request("완료한 저장 취소", json!({}),
        json!({"job_id":queued["result"]["job_id"],"reason":"이미 완료된 저장 조회"})));
    let terminal = client.call(cancel.clone());
    assert_eq!(terminal["result"]["state"], "completed");
    assert_eq!(terminal["result"]["events_cursor"], 3);
    assert_eq!(client.call(status(&queued, 0)), completion);
    let snapshot = client.call(rpc("snapshot.create", job_request("봉인", context,
        json!({"expected_revision":moved,"description":"공개 작업 시험"}))));
    let sealed = client.call(status(&snapshot, 2));
    let reference = &sealed["result"]["events"][0]["operation_result"];
    let original = fs::read(path.join(reference["artifact"]["uri"].as_str().unwrap())).unwrap();
    assert_eq!(reference["revision_id"], json!(moved));
    assert_eq!(original.len() as u64, reference["artifact"]["bytes"].as_u64().unwrap());
    drop(client);

    let mut client = Client::start("serve", &path);
    assert_eq!(client.call(save), queued);
    assert_eq!(client.call(status(&snapshot, 2)), sealed);
    assert_eq!(client.call(cancel.clone()), terminal);
    let opened = client.call(rpc("project.open", job_request("다시 열기", json!({}),
        json!({"path":project_path,"open_mode":"recover"}))));
    let reopened = client.call(status(&opened, 2));
    let result = &reopened["result"]["events"][0]["operation_result"];
    assert_eq!(result["saved_revision"], json!(moved));
    assert_eq!(tracewave_core::canonical_bytes(&result["document"]).unwrap(), original);
    drop(client);
    let mut mcp = Client::start("mcp", &path);
    mcp.call(rpc("initialize", json!({"protocolVersion":"2025-11-25"})));
    mcp.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    let mut arguments = cancel["params"].as_object().unwrap().clone();
    arguments.remove("contract_version");
    let reply = mcp.call(rpc("tools/call", json!({"name":"job.cancel","arguments":arguments})));
    assert_eq!(reply["result"]["isError"], false);
    assert_eq!(reply["result"]["structuredContent"], terminal["result"]);
    drop(mcp);
    let project = Project::open(&path).unwrap();
    assert_eq!(project.saved_revision(), moved);
    assert_eq!(project.read_revision(initial_id).unwrap(), initial);
}

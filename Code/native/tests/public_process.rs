//! @brief 공개 JSON-RPC와 MCP가 같은 저장 영수증을 프로세스 사이에서 돌려주는지 확인한다.

use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use tracewave_core::Project;
use uuid::Uuid;

struct Client
{
    child: Child,
    sender: ChildStdin,
    reader: BufReader<ChildStdout>,
}

impl Client
{
    fn start(command: &str, path: &Path) -> Self
    {
        Self::start_with_catalog(command, path, None)
    }

    fn start_with_catalog(command: &str, path: &Path, catalog: Option<&Path>) -> Self
    {
        let mut process = Command::new(env!("CARGO_BIN_EXE_tracewave-core"));
        process.arg(command).arg(path).stdin(Stdio::piped()).stdout(Stdio::piped());
        if let Some(catalog) = catalog
        {
            process.env("TRACEWAVE_CATALOG", catalog);
        }
        else
        {
            process.env_remove("TRACEWAVE_CATALOG");
        }
        let mut child = process.spawn().unwrap();
        let sender = child.stdin.take().unwrap();
        let reader = BufReader::new(child.stdout.take().unwrap());
        Self { child, sender, reader }
    }

    fn send(&mut self, request: &Value)
    {
        serde_json::to_writer(&mut self.sender, request).unwrap();
        self.sender.write_all(b"\n").unwrap();
        self.sender.flush().unwrap();
    }

    fn call(&mut self, request: Value) -> Value
    {
        self.send(&request);
        let mut line = String::new();
        assert!(self.reader.read_line(&mut line).unwrap() > 0);
        serde_json::from_str(&line).unwrap()
    }
}

impl Drop for Client
{
    fn drop(&mut self)
    {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn rpc(method: &str, params: Value) -> Value
{
    json!({"jsonrpc":"2.0","id":"검증 요청","method":method,"params":params})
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
    connection.execute_batch("
        PRAGMA user_version=1;
        CREATE TABLE meta (key TEXT,value TEXT);
        CREATE TABLE sources (source_id TEXT,publisher TEXT,title TEXT,url TEXT,local_path TEXT,local_available INTEGER,raw_json TEXT,raw_sha256 TEXT);
        CREATE TABLE products (product_id TEXT,publisher TEXT,product TEXT,dataset_role TEXT,laminate_manufacturer TEXT,raw_json TEXT,raw_sha256 TEXT);
    ").unwrap();
    for (key, value) in [
        ("schema", json!("rfad.catalog/0.1")), ("import_version", json!("rfad.catalog.import/1")),
        ("catalog_id", json!("catalog:fixture")), ("counts", json!({"sources":1,"products":0})),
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
    assert_eq!(status["result"]["counts"], json!({"products":0,"sources":1}));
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

//! @brief 공개 JSON-RPC와 MCP가 같은 저장 영수증을 프로세스 사이에서 돌려주는지 확인한다.

use serde_json::{Value, json};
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
        let mut child = Command::new(env!("CARGO_BIN_EXE_tracewave-core"))
            .arg(command).arg(path)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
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
    assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 4);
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

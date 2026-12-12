//! @brief 평면 도체·유한 급전의 미확정 입력이 두 공개 경로에서 실행으로 이어지지 않는지 확인한다.

use super::*;

const BLOCKED: [(&str, &str); 2] = [
    ("sheet", "native_excitation_and_boundary_contract_unresolved"),
    ("finite_feed", "finite_feed_cross_section_and_terminal_contract_unresolved"),
];

/// @brief 각 유형의 세 가지 격자 수준을 요청과 보고서 검증에 공통으로 쓴다.
fn blocked_cases() -> impl Iterator<Item = (String, &'static str)>
{
    BLOCKED.into_iter().flat_map(|(group, reason)|
    {
        (1..=3).map(move |level| (format!("{group}-{level}"), reason))
    })
}

/// @brief 공개 요청을 직렬화하고 전송 방식에 따른 응답 포장만 걷어낸다.
pub(super) fn call(session: &mut Session, method: &str, input: Value, key: Option<&str>, now: i64) -> Result<Value, Value>
{
    let mut args = json!({"context": {"project_id": session.project().id()}, "input": input});
    if let Some(key) = key
    {
        args["request_key"] = json!(key);
        args["request_key_epoch"] = json!(session.project_mut().issue_epoch(now).unwrap().id);
    }
    let request = match session.transport
    {
        Transport::JsonRpc =>
        {
            args["contract_version"] = json!(VERSION);
            json!({"jsonrpc": "2.0", "id": now, "method": method, "params": args})
        }
        Transport::Mcp => json!({"jsonrpc": "2.0", "id": now, "method": "tools/call",
            "params": {"name": method, "arguments": args}}),
    };
    let reply = session.frame(&canonical_bytes(&request).unwrap(), now).unwrap();
    assert_eq!(reply["id"], now);
    if session.transport == Transport::Mcp
    {
        let content = reply["result"]["structuredContent"].clone();
        return match reply["result"]["isError"].as_bool().unwrap()
        {
            true => Err(content),
            false => Ok(content),
        };
    }
    match reply.get("error")
    {
        Some(error) => Err(error.clone()),
        None => Ok(reply["result"].clone()),
    }
}

/// @brief 계획을 건너뛴 실행 요청도 물리 조건을 먼저 검사하며 예산과 작업 상태를 바꾸지 않는다.
fn check_phases(session: &mut Session, id: &Value, now: i64)
{
    let query = json!({"validation_id": id, "report_id": null});
    let before = call(session, "rf.validation.get", query.clone(), None, now).unwrap();
    let mut time = now;
    for (case, reason) in blocked_cases()
    {
        for phase in ["plan", "prepare", "solve", "postprocess"]
        {
            time += 1;
            let input = json!({"validation_id": id, "case_id": case, "phase": phase});
            let key = format!("{case}-{phase}");
            let error = call(session, "rf.validation.advance", input, Some(&key), time).unwrap_err();
            assert_eq!(error["data"]["domain_code"], "E_UNSUPPORTED", "{key} {error}");
            assert!(error["message"].as_str().unwrap().contains(reason), "{key} {error}");
        }
    }
    let after = call(session, "rf.validation.get", query, None, time + 1).unwrap();
    assert_eq!(after, before);
    assert!(!session.worker_work_pending());
    for field in ["native_solves", "worker_calls", "analysis_seconds", "worker_reserved_seconds", "wall_seconds"]
    {
        assert_eq!(after["usage"][field]["value"], 0, "{field}");
    }
}

/// @brief 실측과 해석의 미확정 상태를 보존하고 차단 행에 합격 수치가 생기지 않았는지 확인한다.
fn check_report(report: &Value)
{
    assert_eq!(report["status"], "partial_evidence");
    assert_eq!(report["physics_validated"], false);
    assert_eq!(report["validation_states"]["measurement"]["state"], "unknown");
    assert_eq!(report["validation_states"]["manufacturing"]["state"], "unknown");
    let cases = report["cases"].as_array().unwrap();
    let rows = report["rows"].as_array().unwrap();
    assert_eq!(rows.iter().filter(|row| row["state"] == "blocked_before_execution").count(), 6);
    for (id, reason) in blocked_cases()
    {
        let case = cases.iter().find(|case| case["case_id"] == id).unwrap();
        assert_eq!(case["phase_states"], json!({}));
        assert_eq!(case["execution_state"], "blocked_before_execution");
        assert_eq!(case["blocked_reason"], reason);
        let row = rows.iter().find(|row| row["case_id"] == id).unwrap();
        assert_eq!(row["state"], "blocked_before_execution");
        assert_eq!(row["reason"], reason);
        for field in ["frequency_hz", "expected", "actual", "error", "tolerance"]
        {
            assert_eq!(row.get(field), Some(&Value::Null), "{id} {field}");
        }
    }
}

/// @brief JSON-RPC로 차단한 여섯 사례를 저장 프로젝트의 MCP 재접속에서도 같은 요청 키로 대조한다.
#[test]
fn blocked_rf_phases_preserve_budget_and_report_across_transports()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("검증 전용 프로젝트");
    let (engine, _) = engine_identity(root.path());
    let mut rpc = Session::new(campaign_project(&path), Transport::JsonRpc).with_openems(&engine);
    let revision = rpc.project().saved_revision();
    let mut input = json!({"expected_revision": revision, "name": "물리 조건 확인"});
    let preview = call(&mut rpc, "rf.validation.preview", input.clone(), None, 100).unwrap();
    assert_eq!(preview["execution_available"], true);
    input["review_hash"] = preview["review_hash"].clone();
    let created = call(&mut rpc, "rf.validation.create", input, Some("검증 접수"), 101).unwrap();
    let id = &created["validation_id"];
    check_phases(&mut rpc, id, 110);
    let assess = json!({"validation_id": id});
    let receipt = call(&mut rpc, "rf.validation.assess", assess.clone(), Some("판정"), 140).unwrap();
    let query = json!({"validation_id": id, "report_id": receipt["report_id"]});
    let report = call(&mut rpc, "rf.validation.get", query.clone(), None, 141).unwrap();
    check_report(&report);
    drop(rpc);

    let mut mcp = Session::new(Project::open(&path).unwrap(), Transport::Mcp).with_openems(&engine);
    let hello = json!({"jsonrpc": "2.0", "id": 150, "method": "initialize", "params": {"protocolVersion": "2025-11-25"}});
    assert!(mcp.dispatch(&hello, 150).unwrap()["result"].is_object());
    let ready = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert!(mcp.dispatch(&ready, 151).is_none());
    check_phases(&mut mcp, id, 160);
    assert_eq!(call(&mut mcp, "rf.validation.assess", assess, Some("판정"), 190).unwrap(), receipt);
    assert_eq!(call(&mut mcp, "rf.validation.get", query, None, 191).unwrap(), report);
    assert_eq!(mcp.project().saved_revision(), revision);
    assert_eq!(mcp.project().head(), revision);
}

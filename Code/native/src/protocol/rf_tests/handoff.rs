//! @brief JSON-RPC에서 발행한 RF 판정의 범위와 MCP 재접속 뒤 과거 인계 영수증을 검증한다.

use super::*;
use super::blocked::call;
use std::io::Read;

/// @brief 실행기 없이 같은 저장 개정에서 독립적인 캠페인과 스냅샷을 만든다.
fn campaign(session: &mut Session, key: &str, now: i64) -> Value
{
    let mut input = json!({"expected_revision": session.project().saved_revision(), "name": "같은 설계 검증"});
    let preview = call(session, "rf.validation.preview", input.clone(), None, now).unwrap();
    input["review_hash"] = preview["review_hash"].clone();
    call(session, "rf.validation.create", input, Some(key), now + 1).unwrap()
}

/// @brief 계획에 대한 미확립 판정을 실제로 봉인한다.
fn assess(session: &mut Session, campaign: &Value, key: &str, now: i64) -> Value
{
    let input = json!({"validation_id": campaign["validation_id"]});
    let report = call(session, "rf.validation.assess", input, Some(key), now).unwrap();
    assert_eq!(report["status"], "partial_evidence");
    report
}

/// @brief 내용 해시와 스냅샷 식별자만 공개 입력으로 전달한다.
fn pin(campaign: &Value) -> Value
{
    let snapshot = &campaign["snapshot"];
    json!({"snapshot_id": snapshot["snapshot_id"], "content_hash": snapshot["content_hash"]})
}

/// @brief 판정 한 건의 공개 근거 선택을 구성한다.
fn selection(report: &Value) -> Value
{
    json!({"kind": "verification_report", "id": report["report_id"]})
}

/// @brief 같은 개정과 같은 내용의 두 캠페인이 판정 목록을 공유하지 않으며 과거 발행은 원래대로 재전송된다.
#[test]
fn rf_reports_preserve_snapshot_scope_and_previous_handoff()
{
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("독립 판정과 인계");
    let mut rpc = Session::new(campaign_project(&path), Transport::JsonRpc);
    let first = campaign(&mut rpc, "첫 캠페인", 100);
    let query = json!({"snapshot": pin(&first), "kinds": ["verification_report"], "records": [], "offset": 0, "limit": 1});
    let empty = call(&mut rpc, "evidence.query", query.clone(), None, 102).unwrap();
    assert_eq!(empty["total"], 0);
    let input = json!({"snapshot": pin(&first), "records": [], "inclusion": "design_and_report", "rights_confirmed": false});
    let prior = call(&mut rpc, "package.preview", input.clone(), None, 103).unwrap();
    let mut publish = input.clone();
    publish["review_hash"] = prior["review_hash"].clone();
    let epoch = rpc.project_mut().issue_epoch(104).unwrap().id;
    let issued = call(&mut rpc, "package.build", publish.clone(), Some("판정 전 발행"), 105).unwrap();
    let read = json!({"package_id": issued["package_id"], "sha256": issued["artifact"]["sha256"], "offset": 0});
    let original = call(&mut rpc, "package.read", read.clone(), None, 106).unwrap();
    assert!(original["next_offset"].is_null());
    let history = [
        assess(&mut rpc, &first, "첫 판정", 107),
        assess(&mut rpc, &first, "두 번째 판정", 108),
    ];
    let second = campaign(&mut rpc, "다른 캠페인", 109);
    assert_eq!(first["snapshot"]["content_hash"], second["snapshot"]["content_hash"]);
    assert_ne!(first["snapshot"]["snapshot_id"], second["snapshot"]["snapshot_id"]);
    let unrelated = assess(&mut rpc, &second, "다른 판정", 111);
    let first_page = call(&mut rpc, "evidence.query", query.clone(), None, 112).unwrap();
    assert_eq!(first_page["total"], 2);
    assert_eq!(first_page["next_offset"], 1);
    let mut next = query.clone();
    next["offset"] = json!(1);
    let last_page = call(&mut rpc, "evidence.query", next, None, 113).unwrap();
    assert_eq!(first_page["index_hash"], last_page["index_hash"]);
    assert_ne!(first_page["items"][0]["id"], last_page["items"][0]["id"]);
    for row in [&first_page["items"][0], &last_page["items"][0]]
    {
        let report = history.iter().find(|report| report["report_id"] == row["id"]).unwrap();
        assert_eq!(row["detail"]["validation_id"], first["validation_id"]);
        assert_eq!(row["detail"]["assessment_hash"], report["assessment_hash"]);
        assert_eq!(row["detail"]["created_at"], report["created_at"]);
        assert_eq!(row["artifact"], report["artifact"]);
        assert_eq!(row["artifact_state"], "registered");
        assert_eq!(row["status"], "partial_evidence");
    }
    let mut wrong = query.clone();
    wrong["records"] = json!([selection(&unrelated)]);
    let error = call(&mut rpc, "evidence.query", wrong, None, 114).unwrap_err();
    assert_eq!(error["data"]["domain_code"], "E_CONFLICT");
    let mut mixed = input.clone();
    mixed["records"] = json!([selection(&unrelated)]);
    mixed["inclusion"] = json!("include_selected_files");
    mixed["rights_confirmed"] = json!(true);
    let error = call(&mut rpc, "package.preview", mixed, None, 115).unwrap_err();
    assert_eq!(error["data"]["domain_code"], "E_CONFLICT");
    let current = call(&mut rpc, "package.preview", input, None, 116).unwrap();
    assert_ne!(prior["review_hash"], current["review_hash"]);
    let stale = call(&mut rpc, "package.build", publish.clone(), Some("새 발행"), 117).unwrap_err();
    assert_eq!(stale["data"]["domain_code"], "E_CONFLICT");
    drop(rpc);

    let mut mcp = Session::new(Project::open(&path).unwrap(), Transport::Mcp);
    let hello = json!({"jsonrpc": "2.0", "id": 120, "method": "initialize", "params": {"protocolVersion": "2025-11-25"}});
    assert!(mcp.dispatch(&hello, 120).unwrap()["result"].is_object());
    assert!(mcp.dispatch(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), 121).is_none());
    assert_eq!(call(&mut mcp, "evidence.query", query, None, 122).unwrap(), first_page);
    assert_eq!(call(&mut mcp, "package.build", publish, Some("판정 전 발행"), 123).unwrap(), issued);
    let key = json!({"request_key": "판정 전 발행", "request_key_epoch": epoch});
    let receipt = call(&mut mcp, "package.receipt", key, None, 124).unwrap();
    assert_eq!(receipt["status"], "found");
    assert_eq!(receipt["response"], issued);
    assert_eq!(call(&mut mcp, "package.read", read, None, 125).unwrap(), original);
}

/// @brief 선택한 판정만 공유하며 원문 손상으로 거절된 발행에는 영수증을 남기지 않는다.
#[test]
fn rf_handoff_copies_only_the_selected_immutable_report()
{
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("선택 판정의 원문");
    let mut rpc = Session::new(campaign_project(&path), Transport::JsonRpc);
    let first = campaign(&mut rpc, "고정 캠페인", 200);
    let chosen = assess(&mut rpc, &first, "인계할 판정", 202);
    let other = assess(&mut rpc, &first, "등록만 할 판정", 203);
    let mut input = json!({"snapshot": pin(&first), "records": [selection(&chosen)],
        "inclusion": "include_selected_files", "rights_confirmed": false});
    let denied = call(&mut rpc, "package.preview", input.clone(), None, 204).unwrap_err();
    assert_eq!(denied["data"]["domain_code"], "E_CONFLICT");
    input["rights_confirmed"] = json!(true);
    let selected = chosen["artifact"]["uri"].as_str().unwrap();
    let skipped = other["artifact"]["uri"].as_str().unwrap();
    let raw = std::fs::read(path.join(selected)).unwrap();
    let source: Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(source["physics_validated"], false);
    assert_eq!(source["validation_states"]["measurement"]["state"], "unknown");
    assert_eq!(source["validation_states"]["manufacturing"]["state"], "unknown");
    assert_eq!(canonical_hash(&source).unwrap(), chosen["assessment_hash"]);
    let mut damaged = raw.clone();
    damaged[0] = b' ';
    std::fs::write(path.join(skipped), &damaged).unwrap();
    let preview = call(&mut rpc, "package.preview", input.clone(), None, 205).unwrap();
    let records = preview["preview_records"].as_array().unwrap();
    for (report, state) in [(&chosen, "included"), (&other, "registered_reference_only")]
    {
        let row = records.iter().find(|row| row["id"] == report["report_id"]).unwrap();
        assert_eq!(row["copy_state"], state);
        assert_eq!(row["selected_for_copy"], state == "included");
    }
    input["review_hash"] = preview["review_hash"].clone();
    let epoch = rpc.project_mut().issue_epoch(206).unwrap().id;
    std::fs::write(path.join(selected), &damaged).unwrap();
    let rejected = call(&mut rpc, "package.build", input.clone(), Some("선택 사본"), 207).unwrap_err();
    assert_eq!(rejected["data"]["domain_code"], "E_HASH");
    let key = json!({"request_key": "선택 사본", "request_key_epoch": epoch});
    let receipt = call(&mut rpc, "package.receipt", key, None, 208).unwrap();
    assert_eq!(receipt["status"], "unresolved");
    std::fs::write(path.join(selected), &raw).unwrap();
    let issued = call(&mut rpc, "package.build", input, Some("선택 사본"), 209).unwrap();
    let zip = directory.path().join("선택한 판정.rfad.zip");
    let id = serde_json::from_value(issued["package_id"].clone()).unwrap();
    let digest = issued["artifact"]["sha256"].as_str().unwrap();
    let package = rpc.project().desktop_package_copy(crate::DesktopPackageKind::Handoff, id, digest).unwrap();
    package.save_to(&zip).unwrap();
    let file = std::fs::File::open(zip).unwrap();
    let mut archive = zip::ZipArchive::new(file).unwrap();
    let mut copied = Vec::new();
    archive.by_name(&format!("workspace/{selected}")).unwrap().read_to_end(&mut copied).unwrap();
    assert_eq!(copied, raw);
    assert!(archive.by_name(&format!("workspace/{skipped}")).is_err());
}

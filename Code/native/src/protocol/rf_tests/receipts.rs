//! @brief RF 검증 캠페인의 영수증·재전송과 실행기 변경 및 예산 소진을 검증한다.

use super::*;

/// @brief 실행기 없는 캠페인의 판정 해시와 공개 재전송을 프로세스 재시작 뒤에도 검증한다.
#[test]
fn rf_validation_preserves_review_report_and_receipts()
{
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("독립 검증 프로젝트");
    let project = campaign_project(&path);
    let project_id = project.id();
    let revision = project.head();
    let mut session = Session::new(project, Transport::JsonRpc);
    let epoch = session.project_mut().issue_epoch(100).unwrap().id;
    let read = |input| json!({"contract_version": VERSION, "context": {"project_id": project_id}, "input": input});
    let request = |input, key|
    {
        let mut request = read(input);
        request["request_key"] = json!(key);
        request["request_key_epoch"] = json!(epoch);
        request
    };
    let preview = session.rpc(json!(1), "rf.validation.preview", &read(json!({
        "expected_revision": revision, "name": "빈 합성 사례"
    })), 101);
    assert_eq!(preview["result"]["execution_available"], false);
    let create = request(json!({"expected_revision": revision, "name": "빈 합성 사례",
        "review_hash": preview["result"]["review_hash"]}), "고정 검증 접수");
    let created = session.rpc(json!(2), "rf.validation.create", &create, 102);
    let id = &created["result"]["validation_id"];
    assert!(id.is_string(), "{created}");
    assert_eq!(session.project().snapshots().count(), 1);
    let advance = request(json!({"validation_id": id, "case_id": "dipole-1", "phase": "plan"}), "실행기 없음");
    let blocked = session.rpc(json!(3), "rf.validation.advance", &advance, 103);
    assert_eq!(blocked["error"]["data"]["domain_code"], "E_VERSION");
    let assess = request(json!({"validation_id": id}), "판정 접수");
    let first = session.rpc(json!(4), "rf.validation.assess", &assess, 104)["result"].clone();
    assert_eq!(first["status"], "partial_evidence");
    let report = read(json!({"validation_id": id, "report_id": first["report_id"]}));
    drop(session);
    let mut session = Session::new(Project::open(&path).unwrap(), Transport::JsonRpc);
    assert_eq!(session.rpc(json!(5), "rf.validation.assess", &assess, 105)["result"], first);
    let mut reopened = session.rpc(json!(6), "rf.validation.get", &report, 106)["result"].clone();
    assert_eq!(reopened["rows"].as_array().unwrap().len(), 9);
    assert_eq!(reopened["assessment_hash"], first["assessment_hash"]);
    reopened["assessment_hash"] = Value::Null;
    assert_eq!(json!(canonical_hash(&reopened).unwrap()), first["assessment_hash"]);
    let artifact = path.join(first["artifact"]["uri"].as_str().unwrap());
    let mut bytes = std::fs::read(&artifact).unwrap();
    bytes[0] = b' ';
    std::fs::write(artifact, bytes).unwrap();
    let corrupt = session.rpc(json!(7), "rf.validation.get", &report, 107);
    assert_eq!(corrupt["error"]["data"]["domain_code"], "E_HASH");

    let (executable, transform) = engine_identity(directory.path());
    session.openems = Some(executable);
    let input = json!({"expected_revision": revision, "name": "시간 예산 경계"});
    let preview = session.rpc(json!(8), "rf.validation.preview", &read(input.clone()), 108);
    let mut input = input;
    input["review_hash"] = preview["result"]["review_hash"].clone();
    let created = session.rpc(json!(9), "rf.validation.create", &request(input, "시간 예산 접수"), 109);
    let id = &created["result"]["validation_id"];
    assert!(id.is_string(), "{created}");
    let plan = request(json!({"validation_id": id, "case_id": "dipole-1", "phase": "plan"}), "첫 예약");
    let accepted = session.rpc(json!(10), "rf.validation.advance", &plan, 110);
    assert_eq!(accepted["result"]["phase"], "plan");
    std::fs::write(&transform, b"changed nf2ff identity").unwrap();
    let advance = request(json!({"validation_id": id, "case_id": "dipole-2", "phase": "plan"}), "새 예약");
    let changed = session.rpc(json!(11), "rf.validation.advance", &advance, 111);
    assert_eq!(changed["error"]["data"]["domain_code"], "E_VERSION");
    std::fs::write(&transform, b"nf2ff fixture identity").unwrap();
    let exceeded = session.rpc(json!(12), "rf.validation.advance", &advance, 10911);
    assert_eq!(exceeded["error"]["data"]["domain_code"], "E_RESOURCE");
    assert_eq!(session.rpc(json!(13), "rf.validation.advance", &plan, 10911)["result"], accepted["result"]);
    let view = session.rpc(json!(14), "rf.validation.get", &read(json!({"validation_id": id, "report_id": null})), 10911);
    assert_eq!(view["result"]["usage"]["native_solves"]["value"], 0);
    assert_eq!(view["result"]["usage"]["worker_calls"]["value"], 0);
    assert_eq!(view["result"]["usage"]["wall_seconds"]["value"], 10801);
    assert!(view["result"]["cases"][1]["phase_states"].as_object().unwrap().is_empty());
}

//! @brief 비교한 후보를 별도 프로젝트에만 채택하고 원본 개정과 과거 계산을 유지한다.

use super::{FIXTURE, pinned};
use crate::project::recorded_fixture::open_copy;
use crate::{ComparisonQuery, ComplexComparison, HistoryRequest, Project};
use serde_json::{Value, json};
use std::fs;
use uuid::Uuid;

const STUDY: &str = "aa62f046-fe98-430c-b841-9c16c089c5d4";
const WIDTH: &str = "4119ba77-6777-4706-a649-4e9379a3b2a5";
const DERIVED: &str = "fbebb256-a1f9-43a8-872c-482f1fd80553";

/// @brief 고정한 7 mm 실행과 6 mm 후보 3의 세 주파수에서 우측에서 좌측을 뺀 복소 차이를 읽는다.
fn compare(project: &Project, left: &Value, right: &Value) -> Value
{
    let query = ComplexComparison { channel: [0, 0], right_port_order: vec![0], offset: 0, limit: 8 };
    let page = project.compare_results(left, right, ComparisonQuery::Complex(query)).unwrap();
    assert_eq!(page["difference_definition"], "right_minus_left");
    assert_eq!(page["points"].as_array().unwrap().len(), 3);
    for (index, frequency) in [3e9, 3.045e9, 3.1e9].iter().enumerate()
    {
        let point = &page["points"][index];
        assert_eq!(point["frequency_hz"].as_f64(), Some(*frequency));
        assert_eq!(point["status"], "comparable");
    }
    let delta = &page["points"][0]["difference_ri"];
    assert!((delta[0].as_f64().unwrap() - 0.128523157).abs() < 5e-10);
    assert!((delta[1].as_f64().unwrap() + 0.0616932054).abs() < 5e-11);
    page
}

/// @brief 틀린 결과 핀과 검토 뒤 바뀐 사유는 사본을 만들 수 없고 확인한 요청만 게시한다.
fn publish(project: &Project, left: &Value, right: &Value) -> Value
{
    let context = project.sweep_selection_context(&json!({"study_id":STUDY, "index":2})).unwrap();
    assert_eq!(context["eligibility"]["can_select"], true, "{context}");
    assert_eq!(context["source_pin"], right["pin"]);
    let mut input = json!({
        "expected_revision":project.head(), "study_id":STUDY, "index":2,
        "definition_hash":context["definition_hash"], "source_pin":left["pin"],
        "name":"폭 6 mm 검토 사본", "path":context["defaults"]["path"], "reason":"원본과 후보 차이 확인"
    });
    let refused = project.preview_sweep_selection(&input).unwrap();
    assert_eq!(refused["can_apply"], false);
    assert!(refused["review_hash"].is_null());
    input["source_pin"] = right["pin"].clone();
    let preview = project.preview_sweep_selection(&input).unwrap();
    assert_eq!(preview["can_apply"], true, "{preview}");
    assert_eq!(preview["copy_summary"]["source_revision_matches_current"], false);
    assert_eq!(preview["changes"][0]["id"], WIDTH);
    assert_eq!(preview["changes"][0]["before"]["value_si"].as_f64(), Some(0.007));
    assert_eq!(preview["changes"][0]["after"]["value_si"].as_f64(), Some(0.006));
    let hash = preview["review_hash"].as_str().unwrap();
    let mut changed = input.clone();
    changed["reason"] = json!("검토하지 않은 사유");
    assert!(project.publish_sweep_selection(&changed, hash).is_err());
    assert!(project.recover_sweep_selection().unwrap().is_none());
    let receipt = project.publish_sweep_selection(&input, hash).unwrap();
    assert_eq!(receipt["scope"], "editing_copy_only");
    assert_eq!(receipt["source_pin"], right["pin"]);
    assert_ne!(receipt["new_project_id"], json!(project.id()));
    receipt
}

/// @brief 원래 수량과 파생식, 채택 출처를 한 편집 단위로 취소하고 동일 요청을 재전송한다.
fn check_history(copy: &mut Project, receipt: &Value)
{
    let saved = copy.saved_revision();
    assert_eq!(json!(saved), receipt["revision_id"]);
    assert_eq!(copy.head(), saved);
    assert_eq!(copy.revision_ids().count(), 2);
    let adopted = copy.read_revision(saved).unwrap();
    let parameters = &adopted["parameters"];
    assert_eq!(parameters[WIDTH]["quantity"]["value_si"].as_f64(), Some(0.006));
    assert_eq!(parameters[DERIVED]["quantity"]["value_si"].as_f64(), Some(0.007));
    assert_eq!(parameters[DERIVED]["expression"]["text"], "폭 + 1 mm");
    let records = adopted["extensions"]["rfad.sweep-selection"]["records"].as_array().unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["source_revision_id"], "7fe09e60-24f1-4f49-9840-f7d325374974");
    assert_eq!(records[0]["source_pin"], receipt["source_pin"]);
    assert_eq!(records[0]["scope"], "editing_copy_only");
    assert_eq!(records[0]["study_id"], STUDY);
    assert_eq!(records[0]["index"], 2);
    assert_eq!(records[0]["reason"], "원본과 후보 차이 확인");
    let request = |expected_revision| HistoryRequest
    {
        request_key: Uuid::new_v4(), command_id: Uuid::new_v4(), expected_revision
    };
    let undo = request(saved);
    let undone = copy.undo(&undo).unwrap();
    assert_eq!(copy.undo(&undo).unwrap(), undone);
    let original = copy.read_revision(undone.new_revision).unwrap();
    assert_eq!(original["parameters"][WIDTH]["quantity"]["value_si"].as_f64(), Some(0.007));
    assert_eq!(original["parameters"][DERIVED]["quantity"]["value_si"].as_f64(), Some(0.008));
    assert_eq!(original["parameters"][DERIVED]["expression"], parameters[DERIVED]["expression"]);
    assert!(original["extensions"].get("rfad.sweep-selection").is_none());
    let redo = request(undone.new_revision);
    let restored = copy.redo(&redo).unwrap();
    assert_eq!(copy.redo(&redo).unwrap(), restored);
    let current = copy.read_revision(restored.new_revision).unwrap();
    assert_eq!(current["parameters"], *parameters);
    assert_eq!(current["extensions"], adopted["extensions"]);
    assert_eq!(copy.saved_revision(), saved);
    assert_eq!(copy.revision_ids().count(), 4);
}

/// @brief 원본을 닫았다 다시 열고 같은 영수증과 독립 사본 하나만 남는지 확인한다.
#[test]
#[ignore = "436 S40의 실제 파생 스윕 승인 사본이 필요합니다."]
fn approved_candidate_is_adopted_once_without_replacing_previous_results()
{
    let root = tempfile::tempdir().unwrap();
    let projects = root.path().join("projects");
    fs::create_dir(&projects).unwrap();
    let project = open_copy(FIXTURE, &projects, "Rust 파생 스윕",
        "550293d592b81cda3bb69e9f15b04106eaed600c2e399999a235984959e40955");
    let source = project.root.clone();
    let state = fs::read(source.join("state.json")).unwrap();
    assert_eq!(project.saved_revision().to_string(), "e10bb69b-05a8-425e-8177-de2e93706456");
    let left = pinned(&project, json!({"kind":"solver","artifact_id":"720ca8e4-a3d4-403a-8b4d-a55355831549"}));
    let right = pinned(&project, json!({"kind":"sweep","study_id":STUDY,"index":2}));
    let before = compare(&project, &left, &right);
    let receipt = publish(&project, &left, &right);
    drop(project);

    let project = Project::open(&source).unwrap();
    assert_eq!(project.retry_sweep_selection().unwrap(), receipt);
    let (path, id) = project.sweep_selection_copy_location().unwrap();
    assert_eq!(json!(id), receipt["new_project_id"]);
    assert_eq!(fs::read_dir(&projects).unwrap().count(), 2);
    let mut copy = Project::open(&path).unwrap();
    assert_eq!(copy.id(), id);
    check_history(&mut copy, &receipt);
    drop(copy);
    project.acknowledge_sweep_selection().unwrap();
    assert!(project.recover_sweep_selection().unwrap().is_none());
    assert_eq!(compare(&project, &left, &right), before);
    assert_eq!(fs::read(source.join("state.json")).unwrap(), state);
}

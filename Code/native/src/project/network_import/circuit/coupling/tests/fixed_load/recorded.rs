//! @brief 시안 77의 저장 개정 사본에서 입력 페이지와 새 결합 전의 원문 무결성을 대조한다.

use super::*;
use crate::PinnedResultQuery;
use crate::project::recorded_fixture::open_copy;
use std::path::Path;

const LONG_LOAD: &str = "e59716a5-5f36-523c-a85d-b591f1fb8833";
const S_LOAD: &str = "89da1814-8be7-5f9b-90c8-a06ad9d1417b";
const Z_LOAD: &str = "87548821-3ef8-5ed3-967e-4740f40a5cc2";
const CIRCUIT: &str = "3dbe4f72-391a-565a-9986-6576390ae020";

/// @brief 원본을 복사한 뒤 검증 기록 436의 저장 개정을 확인한다.
fn approved(base: &Path) -> Project
{
    let project = open_copy("TRACEWAVE_S11_MATCHING_INPUT", base, "Rust",
        "e2427eefc1711942fc491cd9a60d231c7b3da5b9c16ababf2ea2907a98071206");
    assert_eq!(project.saved_revision().to_string(), "43616fca-9a68-4e84-a48d-4d3dd4b69d70");
    assert_eq!(project.head(), project.saved_revision());
    project
}

/// @brief 저장 개정의 부하를 지정하며 결합 후 자료와 구분한다.
fn selection(project: &Project, id: &str) -> Value
{
    json!({"kind":"network", "dataset_id":id, "revision_id":project.saved_revision(), "snapshot_id":null})
}

/// @brief 원본·파일·공개 내용 해시를 구분하고 1,001개 직접 표본과 승인 페이지의 경계를 대조한다.
#[test]
#[ignore = "TRACEWAVE_S11_MATCHING_INPUT에 시안77 정합 입력 검수본이 필요합니다."]
fn approved_long_load_preserves_all_samples_and_pins()
{
    let base = tempfile::tempdir().unwrap();
    let project = approved(base.path());
    let source = selection(&project, LONG_LOAD);
    let description = project.describe_result(&source).unwrap();
    let pin = &description["pin"];
    let entry = project.pinned_network_record(&source, pin).unwrap();
    assert_eq!(entry["created_revision"], "1aab3d33-85ba-48ac-9cbd-0579853ff009");
    assert_eq!(entry["raw"]["bytes"], 127233);
    assert_eq!(entry["raw"]["sha256"], "f676cb1008de538a75c992a266e627c2ed86ffe66de4d60a06a922302015cf58");
    assert_eq!(entry["dataset"]["sha256"], "9ef509241237153ebc781354a46820a82c9fc123e83ff43897bf4abe5fc69fc4");
    assert_eq!(pin["dataset_sha256"], "9d06128d4c15c0aba95ca14da8e12ecdc4e83179e51e6e3c0aea5b7fe259c176");

    let load = project.read_fixed_load(&entry).unwrap();
    assert_eq!(pin["dataset_sha256"], canonical_hash(&load).unwrap());
    assert_eq!(load["reference_planes"], json!(["시험 기준면"]));
    assert_eq!(description["descriptor"]["z0_frequency_dependent"], false);
    assert_eq!(description["descriptor"]["sample_count"], 1001);
    for index in 0_usize..1001
    {
        assert_eq!(load["frequency_hz"][index].as_f64(), Some(1e9 + index as f64 * 1e6));
        assert_eq!(load["z0_ohm"][index], json!([[50.0, 0.0]]));
        assert_eq!(load["values_ri"][index][0][0], json!([0.13, -0.02]));
        assert_eq!(load["sample_status"][index][0][0], "valid");
    }
    for (offset, length, next) in [(0, 8, Some(8)), (8, 8, Some(16)), (1000, 1, None)]
    {
        let page = project.read_pinned_result(&source, pin,
            PinnedResultQuery::Page {channel:[0, 0], offset, limit:8}).unwrap();
        assert_eq!(&page["pin"], pin);
        assert_eq!(page["page"]["next_offset"], json!(next));
        let samples = page["page"]["samples"].as_array().unwrap();
        assert_eq!(samples.len(), length);
        assert_eq!(samples[0]["frequency_hz"], load["frequency_hz"][offset]);
        assert_eq!(samples[0]["z0_ohm"], load["z0_ohm"][offset]);
        assert_eq!(samples[0]["real"], load["values_ri"][offset][0][0][0]);
        assert_eq!(samples[0]["imag"], load["values_ri"][offset][0][0][1]);
    }
}

/// @brief 고정 부하와 검토할 외부 회로를 모두 지정한다.
fn request(project: &Project, load: &str, circuit: &str) -> Value
{
    json!({"expected_revision":project.head(), "operation":"circuit_apply",
        "parameters":{"name":"고정 부하 검토", "dataset_id":load, "circuit_id":circuit}})
}

/// @brief S와 Z의 주파수별 기준표와 미기록을 읽고 기준면 불일치·미정 시간 규약·복소 Z0를 차단한다.
#[test]
#[ignore = "TRACEWAVE_S11_MATCHING_INPUT에 시안77 정합 입력 검수본이 필요합니다."]
fn approved_short_loads_preserve_references_and_reject_unknown_conditions()
{
    let base = tempfile::tempdir().unwrap();
    let project = approved(base.path());
    for (id, kind, expected) in [
        (S_LOAD, "S", [25., 50., 50., 50., 75., 30., 30., 50.]),
        (Z_LOAD, "Z", [50.; 8]),
    ]
    {
        let source = selection(&project, id);
        let detail = project.describe_result(&source).unwrap();
        assert_eq!(detail["descriptor"]["parameter_kind"], kind);
        assert_eq!(detail["descriptor"]["z0_frequency_dependent"], kind == "S");
        let page = project.read_pinned_result(&source, &detail["pin"],
            PinnedResultQuery::Page {channel:[0, 0], offset:0, limit:8}).unwrap();
        let samples = page["page"]["samples"].as_array().unwrap();
        assert_eq!(samples.len(), expected.len());
        for (sample, z0) in samples.iter().zip(expected)
        {
            assert_eq!(sample["z0_ohm"], json!([[z0, 0.0]]));
        }
        assert_eq!(samples[2]["frequency_hz"].as_f64(), Some(1.5e9));
        assert_eq!(samples[2]["status"], "missing");
        assert!(samples[2]["real"].is_null() && samples[2]["imag"].is_null());
        let review = project.preview_network_edit(&request(&project, id, CIRCUIT)).unwrap();
        assert_eq!(review["can_apply"], true, "{}", review["issues"]);
    }
    for (id, circuit, code) in [
        (S_LOAD, "b03a9de4-970a-5df8-9c2b-62e1c0bbba01", "E_CONFLICT"),
        ("be530fba-aa5b-5ebb-8b1f-e5dbc65cd8f2", CIRCUIT, "E_UNSUPPORTED"),
        ("091e43bc-78bd-5b3b-983e-560ef1da2e75", CIRCUIT, "E_UNSUPPORTED"),
    ]
    {
        let review = project.preview_network_edit(&request(&project, id, circuit)).unwrap();
        assert_eq!(review["can_apply"], false);
        assert_eq!(review["issues"][0]["code"], code);
        assert!(review["review_hash"].is_null());
    }
}

/// @brief 새 결합의 입력 모듈은 새 출처에만 담고 기존 결과의 출처 파일과 정규 자료는 그대로 둔다.
#[test]
#[ignore = "TRACEWAVE_S11_MATCHING_INPUT에 시안77 정합 입력 검수본이 필요합니다."]
fn new_coupling_preserves_recorded_matching_source()
{
    let base = tempfile::tempdir().unwrap();
    let mut project = approved(base.path());
    let old = Uuid::parse_str("d7847365-569d-5bb3-b05d-fe9deb2f62a2").unwrap();
    let prior = project.current_network_record(project.head(), old).unwrap();
    let previous = &prior.0["provenance"]["host_source"];
    assert_eq!(previous["sha256"], "c5922c2403c23e590366e43e9e7325738465b3625892536a665338f2a77792be");
    let historical = project.measurement_artifact(previous, 65536).unwrap();
    let manifest: Value = serde_json::from_slice(&historical).unwrap();
    assert!(manifest["sources"].get("circuit/coupling/input.rs").is_none());
    let input = request(&project, S_LOAD, CIRCUIT);
    let review = project.preview_network_edit(&input).unwrap();
    let published = project.apply_circuit_application_review(
        &input, review["review_hash"].as_str().unwrap(), Uuid::new_v4()).unwrap();
    let id = Uuid::parse_str(published["dataset_id"].as_str().unwrap()).unwrap();
    let (data, _) = project.current_network_record(project.head(), id).unwrap();
    let host = &data["provenance"]["host_source"];
    assert_ne!(host, previous);
    let current = project.measurement_artifact_json(host, 65536).unwrap();
    assert_eq!(current["sources"]["circuit/coupling/input.rs"], sha256(include_bytes!("../../input.rs")));
    assert_eq!(data["provenance"]["host_execution"]["identity_hash"], canonical_hash(&current).unwrap());
    assert_eq!(project.measurement_artifact(previous, 65536).unwrap(), historical);
    assert_eq!(project.current_network_record(project.head(), old).unwrap(), prior);
}

/// @brief 검토 후 사본의 원본을 바꾸면 새 적용을 막되 과거 결과·영수증·저장 개정은 유지한다.
#[test]
#[ignore = "TRACEWAVE_S11_MATCHING_INPUT에 시안77 정합 입력 검수본이 필요합니다."]
fn replacing_fixed_input_after_review_keeps_old_result_and_revision()
{
    let base = tempfile::tempdir().unwrap();
    let mut project = approved(base.path());
    let old = selection(&project, "d7847365-569d-5bb3-b05d-fe9deb2f62a2");
    let before = project.describe_result(&old).unwrap();
    let count = project.edit_receipts().count();
    let state = fs::read(project.root.join("state.json")).unwrap();
    let input = request(&project, S_LOAD, CIRCUIT);
    let review = project.preview_network_edit(&input).unwrap();
    let digest = review["review_hash"].as_str().unwrap();

    let source = selection(&project, S_LOAD);
    let pin = &project.describe_result(&source).unwrap()["pin"];
    let entry = project.pinned_network_record(&source, pin).unwrap();
    for field in ["raw", "normalized_hdf5"]
    {
        let path = project.root.join(entry[field]["uri"].as_str().unwrap());
        let preserved = base.path().join(field);
        fs::rename(&path, &preserved).unwrap();
        let mut replaced = fs::read(&preserved).unwrap();
        replaced[0] ^= 1;
        fs::write(&path, replaced).unwrap();
        let blocked = project.preview_network_edit(&input).unwrap();
        assert_eq!(blocked["issues"][0]["code"], "E_HASH");
        assert!(blocked["review_hash"].is_null());
        assert!(matches!(project.apply_circuit_application_review(&input, digest, Uuid::new_v4()),
            Err(Error::Conflict(_))));
        assert_eq!(project.describe_result(&old).unwrap(), before);
        fs::remove_file(&path).unwrap();
        fs::rename(&preserved, &path).unwrap();
    }
    assert_eq!(project.edit_receipts().count(), count);
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
    drop(project);
    let project = Project::open(&base.path().join("Rust")).unwrap();
    assert_eq!(project.describe_result(&old).unwrap(), before);
    assert_eq!(project.preview_network_edit(&input).unwrap()["review_hash"], digest);
}

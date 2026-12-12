//! @brief 시안 73의 두 공개 응답과 재열기한 편집 이력, 이전 설계의 S11을 대조한다.

use crate::Error;
use crate::canonical::sha256;
use crate::project::recorded_fixture::open_copy;
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use uuid::Uuid;

const ENVIRONMENT: &str = "TRACEWAVE_D10_HISTORY";

/// @brief 저장 직전 보존한 공개 응답을 원래 바이트 해시와 대조한다.
fn reference(name: &str, digest: &str) -> Value
{
    let file = PathBuf::from(std::env::var_os(ENVIRONMENT).unwrap()).join(name);
    let bytes = fs::read(file).unwrap();
    assert_eq!(sha256(&bytes), digest);
    serde_json::from_slice(&bytes).unwrap()
}

/// @brief LoRa의 새 이름 한 건만 추가되며 BLE 이력과 주파수 출처, 기존 해석과 누락 자료는 바뀌지 않는다.
#[test]
#[ignore = "436 목표 출처 승인 사본과 당시 LoRa·BLE 공개 원문이 필요합니다."]
fn approved_target_history_matches_public_rows_and_the_old_s11_pin()
{
    let root = tempfile::tempdir().unwrap();
    let project = open_copy(
        ENVIRONMENT, root.path(), "이전 결과",
        "e7a7a28dd5b3cda9167cb0a48b9ebf87f4d13a4d79648cacbdf5f2022e2d1f0b",
    );
    let lora = reference("LoRa 공개 원문.json", "01c37d62d45c79338cc7182624bf525fcc597d90bd9ed45e6b707680018f53a7");
    let ble = reference("BLE 공개 원문.json", "95df258fea6db3f407ae47c4a356726bdb566d583549e6c0b5eea8a21da2cd2e");
    let revision = Uuid::parse_str("09ed09a3-7f8c-4522-b928-ce02b56c4e42").unwrap();
    let previous = Uuid::parse_str("e1c6e56e-0ffb-463b-8370-590403baaf20").unwrap();
    let target = Uuid::parse_str("b7c19211-3650-4973-8604-441fd42dc90d").unwrap();
    let other = Uuid::parse_str("a1e76c93-354c-401c-90c8-21ef9bc5fdec").unwrap();
    let before = fs::read(project.root.join("state.json")).unwrap();
    assert_eq!(project.saved_revision(), revision);
    let report = project.desktop_target_evidence(revision, target).unwrap();
    let public = project.project_evidence(revision, Some(target)).unwrap();
    let bluetooth = project.desktop_target_evidence(revision, other).unwrap();
    for key in ["records", "history_total", "history", "history_context"]
    {
        assert_eq!(report[key], public[key]);
        assert_eq!(bluetooth[key], ble[key]);
    }
    assert_eq!(report["history_total"], 3);
    for key in ["history", "history_context"]
    {
        assert_eq!(&report[key].as_array().unwrap()[1..], lora[key].as_array().unwrap().as_slice());
    }
    assert_eq!(report["history"][0], json!([previous, revision, "target.set", target]));
    assert_eq!(report["history_context"][0]["name"], "LoRa 변경 이력 실기");
    assert_eq!(report["history_context"][0]["reason"], "시안 73 원문 보존 대조");
    assert_eq!(report["history_context"][0]["timestamp"], "2026-12-06 19:13:18 UTC");
    let original = lora["records"][0]["source"].as_str().unwrap();
    assert_eq!(report["records"][0]["source"], format!("{original}\n사용자 변경 사유: 시안 73 원문 보존 대조"));
    let band = |revision|
    {
        let document = project.read_revision(revision).unwrap();
        let targets = document["targets"].as_array().unwrap();
        targets.iter().find(|row| row["id"] == json!(target)).unwrap()["band"].clone()
    };
    let current = band(revision);
    assert_eq!(current, band(previous));
    assert_eq!(current["start"]["status"], "source_default");
    assert_eq!(current["reference"]["status"], "missing");
    assert!(current["reference"]["value_si"].is_null());

    let artifact = Uuid::parse_str("cbf6e6ef-ad9c-4126-9f68-df341aa482cf").unwrap();
    let source = json!({"kind":"solver","artifact_id":artifact});
    let detail = project.describe_result(&source).unwrap();
    assert_eq!(detail["source_revision"]["id"], "67689ca2-8688-462d-8b0b-d267364ca20a");
    assert_eq!(detail["is_current_design"], false);
    assert_eq!(detail["pin"]["dataset_sha256"], "cdee6212cd0ea735691502128d54363567317f717c44fb4f385e5f65f12c2158");
    let samples = project.solver_samples(artifact).unwrap();
    let points = samples["samples"].as_array().unwrap();
    assert_eq!(points.len(), 5);
    for (index, sample) in points.iter().enumerate()
    {
        assert_eq!(sample["frequency_hz"].as_f64(), Some(2e9 + index as f64 * 5e8));
        assert!(sample["s11_db"].as_f64().is_some_and(f64::is_finite));
    }
    let missing = json!({"kind":"network","revision_id":revision,"snapshot_id":null,
        "dataset_id":"dabab70f-0d71-5fd1-8164-606948e0880c"});
    assert!(matches!(project.describe_result(&missing), Err(Error::MissingArtifact(_))));
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), before);
}

//! @brief 고정 부하의 파일 참조와 표본별 기준 임피던스를 검증한다.

use super::*;
use crate::{NetworkFileFormat, SelectedNetworkFile};
use std::fs;

mod recorded;

/// @brief 검토 시 얻은 출처의 파일 해시와 정규 해시 및 현재 입력 검사 모듈의 원문을 대조한다.
#[test]
fn circuit_manifest_pins_matching_input_source()
{
    let base = tempfile::tempdir().unwrap();
    let initial = serde_json::from_slice(include_bytes!("../../../../../../tests/fixtures/initial.json")).unwrap();
    let project = Project::create(&base.path().join("결합 출처"), &initial).unwrap();
    let (engine, files) = project.circuit_sources().unwrap();
    let file = &engine["host_source"];
    let bytes = &files[file["uri"].as_str().unwrap()];
    assert_eq!(file["bytes"], bytes.len());
    assert_eq!(file["sha256"], sha256(bytes));
    let manifest: Value = serde_json::from_slice(bytes).unwrap();
    assert_eq!(engine["host_identity_hash"], canonical_hash(&manifest).unwrap());
    assert_eq!(manifest["schema"], "tracewave.native-circuit-source/0.1");
    assert_eq!(manifest["sources"]["circuit/coupling.rs"], sha256(include_bytes!("../../coupling.rs")));
    assert_eq!(manifest["sources"]["circuit/coupling/input.rs"], sha256(include_bytes!("../input.rs")));
}

/// @brief 정규 JSON이 그대로여도 다른 원문 참조나 손상된 파일로 새 결합을 만들지 않는다.
#[test]
fn fixed_load_checks_imported_bytes_and_provenance()
{
    let base = tempfile::tempdir().unwrap();
    let initial = serde_json::from_slice(include_bytes!("../../../../../../tests/fixtures/initial.json")).unwrap();
    let mut project = Project::create(&base.path().join("고정 부하"), &initial).unwrap();
    let path = base.path().join("원본.s1p");
    fs::write(&path, "# GHz S RI R 50\n1 0.13 -0.02\n").unwrap();
    let file = SelectedNetworkFile::open(path).unwrap();
    let review = project.preview_selected_network_file(&file, NetworkFileFormat::Touchstone).unwrap();
    let source = project.apply_selected_network_file(&file, NetworkFileFormat::Touchstone, &review, Uuid::new_v4()).unwrap();
    let pin = &project.describe_result(&source).unwrap()["pin"];
    let entry = project.pinned_network_record(&source, pin).unwrap();
    let data = project.read_fixed_load(&entry).unwrap();
    assert_eq!(data["provenance"]["source_sha256"], entry["raw"]["sha256"]);

    let mut mismatched = entry.clone();
    mismatched["raw"] = entry["normalized_hdf5"].clone();
    assert!(matches!(project.read_fixed_load(&mismatched), Err(Error::Integrity(_))));
    for key in ["raw", "normalized_hdf5"]
    {
        let path = project.root.join(entry[key]["uri"].as_str().unwrap());
        let original = fs::read(&path).unwrap();
        let mut damaged = original.clone();
        damaged[0] ^= 1;
        fs::write(&path, damaged).unwrap();
        assert!(matches!(project.read_fixed_load(&entry), Err(Error::Integrity(_))));
        fs::remove_file(&path).unwrap();
        assert!(matches!(project.read_fixed_load(&entry), Err(Error::MissingArtifact(_))));
        fs::write(&path, original).unwrap();
    }
    assert_eq!(project.read_fixed_load(&entry).unwrap(), data);
    assert_eq!(&project.describe_result(&source).unwrap()["pin"], pin);
}

/// @brief 첫 표본이 유효해도 마지막 표본의 미정 또는 복소 Z0를 첫 값으로 대체하지 않는다.
#[test]
fn every_load_frequency_requires_its_own_real_reference()
{
    let definition = circuit();
    for (kind, unit) in [("S", "1"), ("Z", "ohm")]
    {
        let mut source = load();
        source["parameter_kind"] = json!(kind);
        source["unit"] = json!(unit);
        source["z0_ohm"][3][0] = Value::Null;
        assert!(matches!(calculate_sweep_network(&source, &definition), Err(Error::Conflict(_))));
        source["z0_ohm"][3][0] = json!([50.0, 2.0]);
        assert!(matches!(calculate_sweep_network(&source, &definition), Err(Error::Unsupported(_))));
    }
}

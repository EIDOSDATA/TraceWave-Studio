//! @brief 436의 한글 경로 세 파일을 독립 사본에서 검토하고 과거 자료와 다시 대조한다.

use super::SelectedCsvColumns;
use crate::{NetworkFileFormat, Project, SelectedNetworkFile};
use crate::project::recorded_fixture::open_copy;
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use uuid::Uuid;

const ENVIRONMENT: &str = "TRACEWAVE_S40_IMPORT";

/// @brief 저장 개정에 고정된 원문이 외부에서 선택한 파일과 바이트 단위로 일치하는지 확인한다.
fn check_source(project: &Project, source: &Value, file: &SelectedNetworkFile)
{
    let detail = project.describe_result(source).unwrap();
    let exported = project.export_pinned_result(source, &detail["pin"], "source").unwrap();
    assert_eq!(exported["sha256"], file.source().1);
    assert_eq!(exported["bytes"], file.source().0);
    assert_eq!(exported["file_name"], file.name());
    assert_eq!(exported["sidecar"]["physical_validation"], "not_established");
}

/// @brief 형식별 원래 옵션, 미기록과 복소 기준을 확인한 뒤 한 명령과 한 영수증만 남긴다.
#[test]
#[ignore = "TRACEWAVE_S40_IMPORT에 436 승인 사본과 세 가지 한글 원문 및 대응 파일이 필요합니다."]
fn approved_imports_preserve_original_files_and_historical_results()
{
    let base = PathBuf::from(std::env::var_os(ENVIRONMENT).unwrap());
    let folder = tempfile::tempdir().unwrap();
    let mut project = open_copy(ENVIRONMENT, folder.path(), "Rust",
        "c99a96d1c30b68c266cdece73ec478fbab3a9fed9f6baf6765d169e710261047");
    let saved = project.saved_revision();
    assert_eq!(saved.to_string(), "35ea890c-5982-487d-bc3a-74db6b3784f2");
    let previous = json!({"kind":"network", "dataset_id":"0ff290b8-e1d4-59b9-ba8e-9d4d97fe9d2b",
        "revision_id":saved, "snapshot_id":null});
    let old_pin = project.describe_result(&previous).unwrap()["pin"].clone();
    let before = project.edit_receipts().count();
    let columns = SelectedCsvColumns::open(base.join("현장 기준 열과 포트.conditions.json")).unwrap();
    let cases = [
        ("현장 안테나 원문.s1p", NetworkFileFormat::Touchstone, 3, 67,
            "d36d33b7-23bd-5bef-8e71-ebbe31dd382b", "2d3b2f1bf307db8ea7985bb055204bc69dbb04c210b86f7c2128afdc9eeb6133"),
        ("현장 두 포트 복소 자료.csv", NetworkFileFormat::Csv(&columns), 101, 18021,
            "36ff29a8-5f4e-5e22-9711-2e2d9ffdc888", "720109b8f2718f43cfc643b074814f79796e073421dec073df0becef4e7637f9"),
        ("부재 표본과 복소 기준.h5", NetworkFileFormat::Hdf5, 2, 8224,
            "f98a2c8f-a3f8-5e69-91c8-6fedd2172547", "97d58bb2684886af98d5ac4d22370048e2d274a9d7adff2bc5db6bfb8f4d592a"),
    ];
    let mut added = Vec::new();
    for (name, format, count, bytes, id, digest) in cases
    {
        let original = json!({"kind":"network", "dataset_id":id, "revision_id":saved, "snapshot_id":null});
        let file = SelectedNetworkFile::open(base.join(name)).unwrap();
        assert_eq!(file.source(), (bytes, digest));
        check_source(&project, &original, &file);
        let (review, parser) = project.preview_selected_network_file_with_interpretation(&file, format).unwrap();
        assert_eq!(review["can_apply"], true, "{review}");
        assert_eq!(review["descriptor"]["sample_count"], count);
        let samples = &review["page"]["samples"];
        match format
        {
            NetworkFileFormat::Touchstone =>
            {
                assert_eq!(parser["format_version"], "1.0");
                assert_eq!(parser["options"]["frequency_unit"], "GHZ");
                assert_eq!(parser["options"]["complex_format"], "RI");
                assert_eq!(parser["options"]["reference_ohm"].as_f64(), Some(50.));
            }
            NetworkFileFormat::Csv(_) =>
            {
                assert_eq!(&parser["mapping"], columns.description().1);
                assert_eq!(samples[0]["z0_ohm"], json!([[50., 0.], [75., 0.]]));
                assert_eq!(samples[0]["real"].as_f64(), Some(-0.11833585943338044));
            }
            NetworkFileFormat::Hdf5 =>
            {
                assert_eq!(review["descriptor"]["invalid_value_count"], 1);
                assert_eq!(samples[0]["z0_ohm"], json!([[50., 2.]]));
                assert_eq!(samples[1]["status"], "missing");
                assert_eq!(samples[1]["z0_ohm"], json!([null]));
                assert!(samples[1]["real"].is_null() && samples[1]["imag"].is_null());
            }
        }
        let command = Uuid::new_v4();
        let source = project.apply_selected_network_file(&file, format, &review, command).unwrap();
        assert_eq!(project.apply_selected_network_file(&file, format, &review, command).unwrap(), source);
        assert_eq!(project.saved_revision(), saved);
        added.push((source, file));
    }
    let latest = project.head();
    project.save(latest).unwrap();
    drop(project);
    let reopened = Project::open(&folder.path().join("Rust")).unwrap();
    assert_eq!(reopened.saved_revision(), latest);
    assert_eq!(reopened.edit_receipts().count(), before + 3);
    for (source, file) in added
    {
        check_source(&reopened, &source, &file);
    }
    assert_eq!(reopened.describe_result(&previous).unwrap()["pin"], old_pin);
    let old = reopened.export_pinned_result(&previous, &old_pin, "source").unwrap();
    assert_eq!(old["sha256"], "8b402d2c10b330dadb53b270073b7c42aa6dc8a3f72302fc4d5554ad86ea1d83");
    assert_eq!(crate::canonical::sha256(&fs::read(base.join("Rust/state.json")).unwrap()),
        "c99a96d1c30b68c266cdece73ec478fbab3a9fed9f6baf6765d169e710261047");
}

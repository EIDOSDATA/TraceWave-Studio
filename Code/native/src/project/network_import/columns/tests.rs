//! @brief 한글 경로의 원문과 정규 CSV 내보내기에 서로 다른 명시 열 대응을 적용한다.

mod recorded;

use super::SelectedCsvColumns;
use crate::{Error, Project, SelectedNetworkFile};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use uuid::Uuid;

/// @brief 허수와 실수를 역순으로 배치한 탭 구분 원문과 사용자가 지정한 대응을 만든다.
fn original(base: &Path) -> (Project, Value, Value)
{
    let initial = serde_json::from_slice(include_bytes!("../../../../tests/fixtures/initial.json")).unwrap();
    let mut project = Project::create(&base.join("측정 자료"), &initial).unwrap();
    let path = base.join("현장 원문.csv");
    fs::write(&path, "\u{feff}주파수\t허수\t실수\r\n2.8\t0.125\t-0.25\r\n3.4\t-0.375\t0.5\r\n").unwrap();
    let file = SelectedNetworkFile::open(path).unwrap();
    let mapping = json!({
        "delimiter":"\t", "header":true, "frequency_column":0, "frequency_unit":"GHz",
        "parameter_kind":"S", "complex_format":"RI", "value_unit":"1", "port_count":1,
        "pairs":[{"row":0, "column":0, "first_column":2, "second_column":1}],
        "ignored_columns":[], "z0_ohm":[75]
    });
    let columns = SelectedCsvColumns::desktop_mapping(mapping.clone(), None);
    let review = project.preview_csv_file(&file, &columns).unwrap();
    assert_eq!(review["can_apply"], true, "{review}");
    let source = project.apply_csv_review(&file, &columns, &review, Uuid::new_v4()).unwrap();
    project.save(project.head()).unwrap();
    (project, source, mapping)
}

/// @brief 원문은 파서가 보존한 탭과 열을, 정규 CSV는 교환 파일에 명시한 열을 사용한다.
#[test]
fn source_and_normalized_csv_reopen_with_their_own_column_orders()
{
    let folder = tempfile::tempdir().unwrap();
    let base = folder.path();
    let (project, source, mapping) = original(base);
    let pin = &project.describe_result(&source).unwrap()["pin"];
    let state = fs::read(project.root.join("state.json")).unwrap();
    for (format, name) in [("source", "보존 사본.csv"), ("csv", "정규 사본.csv")]
    {
        let path = base.join(name);
        let sidecar = project.prepare_result_export(&source, pin, format).unwrap().save_to(&path).unwrap();
        let file = SelectedNetworkFile::open(path).unwrap();
        let columns = SelectedCsvColumns::open(sidecar).unwrap();
        let selected = columns.description().1;
        if format == "source"
        {
            assert_eq!(selected, &mapping);
            assert_eq!(file.desktop_csv_column_names("\t").unwrap(), ["주파수", "허수", "실수"]);
        }
        else
        {
            assert_eq!(selected["delimiter"], ",");
            assert_eq!(selected["frequency_unit"], "Hz");
            assert_eq!(selected["pairs"][0]["first_column"], 1);
            assert!(selected["z0_ohm"].is_null());
        }
        let preview = project.preview_csv_file(&file, &columns).unwrap();
        assert_eq!(preview["can_apply"], true, "{preview}");
        let points = &preview["page"]["samples"];
        assert_eq!(points[0]["frequency_hz"].as_f64(), Some(2.8e9));
        assert_eq!(points[0]["real"].as_f64(), Some(-0.25));
        assert_eq!(points[0]["imag"].as_f64(), Some(0.125));
        assert_eq!(points[1]["real"].as_f64(), Some(0.5));
        assert_eq!(points[1]["imag"].as_f64(), Some(-0.375));
    }
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
}

/// @brief 원본 해시가 다른 CSV 또는 변경한 조건 파일로 검토를 통과하거나 등록할 수 없다.
#[test]
fn restored_mapping_keeps_both_files_pinned_across_manual_edits_and_replay()
{
    let folder = tempfile::tempdir().unwrap();
    let base = folder.path();
    let (mut project, source, mut mapping) = original(base);
    let pin = &project.describe_result(&source).unwrap()["pin"];
    let path = base.join("원문 사본.csv");
    let sidecar = project.prepare_result_export(&source, pin, "source").unwrap().save_to(&path).unwrap();
    let raw = fs::read(&path).unwrap();
    let metadata = fs::read(&sidecar).unwrap();
    let state = fs::read(project.root.join("state.json")).unwrap();
    let seed = SelectedCsvColumns::open(sidecar.clone()).unwrap();
    mapping["z0_ohm"] = json!([60]);
    let columns = SelectedCsvColumns::desktop_mapping(mapping, Some(&seed));
    let mut changed = raw.clone();
    changed.extend_from_slice(b"\r\n");
    fs::write(&path, changed).unwrap();
    let other = SelectedNetworkFile::open(path.clone()).unwrap();
    assert!(matches!(project.preview_csv_file(&other, &columns), Err(Error::Conflict(_))));
    fs::write(&path, &raw).unwrap();
    let file = SelectedNetworkFile::open(path.clone()).unwrap();
    let review = project.preview_csv_file(&file, &columns).unwrap();
    assert_eq!(review["descriptor"]["z0_ohm"][0][0].as_f64(), Some(60.));
    let command = Uuid::new_v4();
    fs::write(&sidecar, [&metadata[..], b" "].concat()).unwrap();
    assert!(matches!(project.apply_csv_review(&file, &columns, &review, command), Err(Error::Conflict(_))));
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
    fs::write(&sidecar, metadata).unwrap();
    let added = project.apply_csv_review(&file, &columns, &review, command).unwrap();
    assert_ne!(added["dataset_id"], source["dataset_id"]);
    assert_ne!(project.head(), project.saved_revision());
    project.save(project.head()).unwrap();
    drop(project);
    fs::remove_file(&path).unwrap();
    fs::remove_file(&sidecar).unwrap();
    let mut reopened = Project::open(&base.join("측정 자료")).unwrap();
    let before = fs::read(reopened.root.join("state.json")).unwrap();
    assert_eq!(reopened.apply_csv_review(&file, &columns, &review, command).unwrap(), added);
    assert_eq!(reopened.edit_receipts().count(), 2);
    assert_eq!(reopened.describe_result(&source).unwrap()["pin"], *pin);
    assert_eq!(fs::read(reopened.root.join("state.json")).unwrap(), before);
}

/// @brief 파서의 해시와 탭 표기 근거가 없는 조건 파일에서는 원문 대응을 추정하지 않는다.
#[test]
fn incomplete_provenance_is_never_used_to_infer_a_mapping()
{
    let folder = tempfile::tempdir().unwrap();
    let (project, source, _) = original(folder.path());
    let pin = &project.describe_result(&source).unwrap()["pin"];
    let exported = project.export_pinned_result(&source, pin, "source").unwrap();
    let path = folder.path().join("조건 사본.json");
    for key in ["mapping_encoding", "source_sha256", "profile"]
    {
        let mut sidecar = exported["sidecar"].clone();
        sidecar["provenance"]["parser"][key] = Value::Null;
        fs::write(&path, serde_json::to_vec(&sidecar).unwrap()).unwrap();
        assert!(SelectedCsvColumns::open(path.clone()).is_err());
    }
    let mut sidecar = exported["sidecar"].clone();
    sidecar["dataset"]["raw"]["sha256"] = json!("0".repeat(64));
    fs::write(&path, serde_json::to_vec(&sidecar).unwrap()).unwrap();
    assert!(matches!(SelectedCsvColumns::open(path), Err(Error::Integrity(_))));
}

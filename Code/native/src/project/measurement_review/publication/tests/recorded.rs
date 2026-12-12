//! @brief 436의 승인 CSV·대응표·프로젝트를 독립 사본으로 만들어 과거 영수증과 새 등록을 대조한다.

use super::*;
use crate::project::recorded_fixture::open_copy;

const ENVIRONMENT: &str = "TRACEWAVE_S40_IMPORT_REVIEW";
const CSV: &str = "동시 등록 원문.csv";
const MAPPING: &str = "수정할 열 대응.json";
const SAVED: &str = "a667d66d-319f-4ab8-9a5c-5d821bf475a8";
const RECORD: &str = "c23b838e-7ab6-5ab3-93ac-f87943331011";
const DATASET: &str = "54b7d449-18eb-5409-bae3-cd9acccb016c";
const RECORD_SHA: &str = "4fbc3ea6bede51a40f1f570a60805ac2683fd895c6fdf8d8645d85cbb0287389";
const CSV_SHA: &str = "31b4503e265b28f45deb91372fe996675ef602d5e4c8b6396d3c1a7e135177d0";

/// @brief 바이트를 확인한 뒤 승인 당시 수동 수정한 실수·허수 열과 기준 임피던스를 재현한다.
fn approved(base: &Path) -> Result<(Project, SelectedNetworkFile, SelectedCsvColumns)>
{
    let source = PathBuf::from(std::env::var_os(ENVIRONMENT).unwrap());
    let project = open_copy(ENVIRONMENT, base, "Rust",
        "bbb51b2210f95a946e12a6548e4bbd441f6627c3bc32a465b25cbce056a19f4d");
    assert_eq!(project.saved_revision().to_string(), SAVED);
    fs::copy(source.join(CSV), base.join(CSV))?;
    fs::copy(source.join(MAPPING), base.join(MAPPING))?;
    let file = SelectedNetworkFile::open(base.join(CSV))?;
    assert_eq!(file.source(), (66, CSV_SHA));
    assert_eq!(sha256(&fs::read(base.join(MAPPING))?),
        "a27cd69cceb1dfaa7986736496b65fb6921f1bcc0a09ca7503cc7690edfe87f9");
    let original = SelectedCsvColumns::open(base.join(MAPPING))?;
    let mut mapping = original.description().1.clone();
    assert_eq!(mapping["pairs"][0]["first_column"], 1);
    assert_eq!(mapping["pairs"][0]["second_column"], 2);
    mapping["pairs"][0]["first_column"] = json!(2);
    mapping["pairs"][0]["second_column"] = json!(1);
    mapping["z0_ohm"] = json!([75.0]);
    Ok((project, file, SelectedCsvColumns::desktop_mapping(mapping, Some(&original))))
}

/// @brief 측정 기록이 고정한 원문·정규 자료·계산 출처와 두 복소 표본을 다시 읽는다.
fn check_record(project: &Project, reference: &Value, dataset: &Value) -> Result<Value>
{
    let (revision, id, hash) = measurement_reference(reference)?;
    let view = project.read_measurement_record(revision, id, hash, OffsetDateTime::now_utc().unix_timestamp())?;
    let anchor = &view["record"]["data_anchor"];
    assert_eq!(view["record_ref"], *reference);
    assert_eq!(view["record"]["data_class"], "synthetic_fixture");
    assert_eq!(anchor["dataset_id"], *dataset);
    assert_eq!(anchor["raw"]["sha256"], CSV_SHA);
    let input = &view["original_input"];
    assert_eq!(input["parameters"]["network"]["source_artifact"], anchor["raw"]);
    assert_eq!(input["parameters"]["network"]["source_transport_sha256"],
        "c8d7f98448e086ead9356851a423817d37c5370b788e76947594a8d6aa02147c");
    assert!(input["parameters"]["network"].get("source_base64").is_none());
    for artifact in [&anchor["raw"], &anchor["dataset"], &anchor["normalized_hdf5"], &input["host_engine"]["host_source"]]
    {
        project.read_artifact_reference(artifact, 1024 * 1024)?;
    }
    let samples = &view["page"]["samples"];
    assert_eq!(samples[0]["real"].as_f64(), Some(-0.25));
    assert_eq!(samples[0]["imag"].as_f64(), Some(0.125));
    assert_eq!(samples[1]["real"].as_f64(), Some(0.5));
    assert_eq!(samples[1]["imag"].as_f64(), Some(-0.375));
    Ok(view["record"].clone())
}

/// @brief 원문과 대응표가 사라진 뒤에도 436의 검토 해시·명령으로 최초 영수증만 돌려받는다.
#[test]
#[ignore = "TRACEWAVE_S40_IMPORT_REVIEW에 436의 동시 등록 승인 사본이 필요합니다."]
fn historical_csv_replay_keeps_the_original_receipt_and_artifacts() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let base = folder.path();
    let (mut project, file, columns) = approved(base)?;
    let input = draft(Uuid::parse_str("3fd6a8f3-28a7-43f3-b883-f36a3da961b8").unwrap());
    let command = Uuid::parse_str("97037a51-6d90-4a71-985f-be73a60132e2").unwrap();
    let hash = "8f9247022630871e2d1d25effb9c4de3cba1ed1206ec78e9bc66676882416949";
    let format = NetworkFileFormat::Csv(&columns);
    let before = files(&project.root)?;
    fs::remove_file(base.join(CSV))?;
    fs::remove_file(base.join(MAPPING))?;
    let reply = project.apply_selected_measurement_import(&file, format, &input, hash, command)?;
    assert_eq!(reply, json!({"id":RECORD, "sha256":RECORD_SHA, "revision_id":SAVED}));
    let record = check_record(&project, &reply, &json!(DATASET))?;
    assert_eq!(record["data_anchor"]["normalized_hdf5"]["sha256"],
        "b5aa51cc72806d5c49169d0b6c48c2ec537042ca9c9e3661d7931f4b721be097");
    let mut changed = input;
    changed["parameters"]["reason"] = json!("영수증의 이유와 다른 입력");
    let conflict = project.apply_selected_measurement_import(&file, format, &changed, hash, command);
    assert!(matches!(conflict, Err(Error::IdempotencyConflict(_))));
    assert_eq!(files(&project.root)?, before);
    Ok(())
}

/// @brief 두 선택 파일의 한 바이트 변경을 따로 거절한 뒤 같은 키로 한 번만 등록하고 저장·재열기한다.
#[test]
#[ignore = "TRACEWAVE_S40_IMPORT_REVIEW에 436의 동시 등록 승인 사본이 필요합니다."]
fn changed_csv_and_mapping_retry_together_without_altering_the_previous_record() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let base = folder.path();
    let (mut project, file, columns) = approved(base)?;
    let old = json!({"id":RECORD, "sha256":RECORD_SHA, "revision_id":SAVED});
    let previous = check_record(&project, &old, &json!(DATASET))?;
    let before = files(&project.root)?;
    let receipts = project.edit_receipts().count();
    let revisions = project.state.revisions.len();
    let input = draft(project.head());
    let command = Uuid::new_v4();
    let format = NetworkFileFormat::Csv(&columns);
    let preview = project.preview_selected_measurement_import(&file, format, &input)?;
    assert_eq!(preview["can_apply"], true, "{preview}");
    let hash = preview["review_hash"].as_str().unwrap();
    for path in [base.join(CSV), base.join(MAPPING)]
    {
        let original = fs::read(&path)?;
        fs::write(&path, [&original[..], b" "].concat())?;
        let rejected = project.apply_selected_measurement_import(&file, format, &input, hash, command);
        assert!(matches!(rejected, Err(Error::Conflict(_))));
        assert_eq!(files(&project.root)?, before);
        fs::write(path, original)?;
    }
    let record = project.apply_selected_measurement_import(&file, format, &input, hash, command)?;
    assert_eq!(record["id"], preview["record_id"]);
    assert_eq!(record["revision_id"], json!(project.head()));
    assert_eq!(project.state.revisions.len(), revisions + 1);
    assert_eq!(project.edit_receipts().count(), receipts + 1);
    project.save(project.head())?;
    drop(project);
    fs::remove_file(base.join(CSV))?;
    fs::remove_file(base.join(MAPPING))?;
    let mut reopened = Project::open(&base.join("Rust"))?;
    let saved = files(&reopened.root)?;
    let replay = reopened.apply_selected_measurement_import(&file, format, &input, hash, command)?;
    assert_eq!(replay, record);
    assert_eq!(reopened.edit_receipts().count(), receipts + 1);
    assert_eq!(reopened.state.revisions.len(), revisions + 1);
    assert_eq!(json!(reopened.saved_revision()), record["revision_id"]);
    check_record(&reopened, &record, &preview["dataset_id"])?;
    assert_eq!(check_record(&reopened, &old, &json!(DATASET))?, previous);
    assert_eq!(files(&reopened.root)?, saved);
    for (path, digest) in before
    {
        if path != reopened.root.join(STATE_FILE)
        {
            assert_eq!(saved.get(&path), Some(&digest));
        }
    }
    Ok(())
}

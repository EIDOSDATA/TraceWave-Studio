//! @brief 436 시료·교정 검수 사본의 고정 기록과 두 첨부를 별개로 확인한다.

use super::NOW;
use crate::canonical::sha256;
use crate::project::recorded_fixture::open_copy;
use crate::{Error, Project};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::fs;
use uuid::Uuid;

const RECORD_HASH: &str = "62580a4f791d1f88f2e524f5994471a5f7b2f06f50240ba82e855577a1e9fbd8";
const CALIBRATION: &str = "bcaf2c41-4328-52a4-9c48-95e6b5d0626a";
const SPECIMEN: &str = "22a3898a-9449-530f-8d2c-619d498d47e1";

/// @brief 한글 원문의 중간 바이트에서 나눈 두 청크가 등록 원문과 일치하는지 확인한다.
fn check_pages(project: &Project, descriptor: &Value, id: &str, length: usize, hash: &str)
{
    let id = Uuid::parse_str(id).unwrap();
    assert_eq!(descriptor["id"], json!(id));
    assert_eq!(descriptor["artifact"]["bytes"], json!(length));
    assert_eq!(descriptor["artifact"]["sha256"], hash);
    let first = project.read_measurement_attachment(id, &json!({"offset":0,"limit":61})).unwrap();
    assert_eq!(first["next_offset"], 61);
    let last = project.read_measurement_attachment(id, &json!({"offset":61,"limit":128})).unwrap();
    assert!(last["next_offset"].is_null());
    let mut bytes = Vec::new();
    for page in [first, last]
    {
        assert_eq!(page["id"], descriptor["id"]);
        assert_eq!(page["role"], descriptor["role"]);
        assert_eq!(page["artifact"], descriptor["artifact"]);
        bytes.extend(STANDARD.decode(page["content_base64"].as_str().unwrap()).unwrap());
    }
    assert_eq!(bytes.len(), length);
    assert_eq!(sha256(&bytes), hash);
}

/// @brief 교정 증명 원문 손상은 차단하되 별개 시료 첨부와 원래 개정 및 미정 근거는 유지한다.
#[test]
#[ignore = "436 시료·교정 승인 사본이 필요합니다."]
fn approved_calibration_and_specimen_have_independent_evidence()
{
    let root = tempfile::tempdir().unwrap();
    let project = open_copy(
        "TRACEWAVE_S40_CALIBRATION", root.path(), "Rust",
        "aafc4d06c393480098c4de610c69731342a507c79565af10549178e5903060a0",
    );
    let revision = Uuid::parse_str("821b7f66-042f-4b4e-8097-1bd8f73c8648").unwrap();
    let id = Uuid::parse_str("2682e7c6-fc58-5264-9499-4cdcba61b4f2").unwrap();
    assert_eq!(project.saved_revision(), revision);
    let state = project.root.join("state.json");
    let before = fs::read(&state).unwrap();
    let original = project.read_measurement_record(revision, id, RECORD_HASH, NOW).unwrap();
    let record = &original["record"];
    assert_eq!(record["data_class"], "synthetic_fixture");
    assert_eq!(record["specimen"]["identifier"]["value"], "합성 시료 TW-67");
    assert_eq!(record["acquisition"]["averages"]["value"], 8);
    assert!(record["acquisition"]["measured_at"].is_null());
    assert_eq!(record["calibration"]["method"]["value"], "시험 SOLT");
    let plane = &record["calibration"]["reference_planes"]["value"][0];
    assert_eq!(plane["port_id"], "a8ceebba-636f-5ff7-8565-ab28bf456215");
    assert_eq!(plane["reference_plane"], "지그 A 입력면");
    let assessment = &original["context_assessment"];
    assert_eq!(assessment["physical_acceptance"], "not_established");
    assert_eq!(assessment["uncertainty_propagation"], "not_performed");
    let diagnostics = assessment["diagnostics"].as_array().unwrap();
    for code in ["plane_unknown", "missing_uncertainty"]
    {
        assert!(diagnostics.iter().any(|row| row["code"] == code));
    }
    let certificate = &record["attachments"][0];
    let specimen = &record["attachments"][1];
    assert_eq!(certificate["role"], "calibration");
    assert_eq!(specimen["role"], "specimen");
    assert_eq!(record["calibration"]["certificate_refs"]["value"], json!([certificate["artifact"]]));
    check_pages(&project, certificate, CALIBRATION, 126,
        "a0dfa8250d7cf9d3887e79a9c710294f7cac8773e788811cd94b4cf068401dcd");

    let file = project.root.join("projects/Rust/measurement-attachments").join(CALIBRATION).join("source.bin");
    let raw = fs::read(&file).unwrap();
    let mut damaged = raw.clone();
    damaged[0] ^= 1;
    fs::write(&file, damaged).unwrap();
    let error = project.read_measurement_record(revision, id, RECORD_HASH, NOW).unwrap_err();
    assert!(matches!(error, Error::Integrity(_)));
    check_pages(&project, specimen, SPECIMEN, 114,
        "4e4bf3561b202ccaabe1b0de8d33c3730694f47bf9c721a48085da920e7e55c4");
    fs::write(&file, raw).unwrap();
    assert_eq!(project.read_measurement_record(revision, id, RECORD_HASH, NOW).unwrap(), original);
    assert_eq!(fs::read(&state).unwrap(), before);
}

/// @brief 검토 뒤 독립 사본의 시료 첨부가 손상되면 적용을 거부하고 복구 뒤 같은 키로 한 번만 게시한다.
#[test]
#[ignore = "TRACEWAVE_S40_CALIBRATION에 436 시료·교정 승인 사본이 필요합니다."]
fn calibration_revision_checks_original_specimen_and_keeps_units_on_retry() -> crate::Result<()>
{
    let root = tempfile::tempdir()?;
    let mut project = open_copy(
        "TRACEWAVE_S40_CALIBRATION", root.path(), "Rust",
        "aafc4d06c393480098c4de610c69731342a507c79565af10549178e5903060a0",
    );
    let path = project.root.clone();
    let before = fs::read(path.join("state.json"))?;
    let count = project.edit_receipts().count();
    let revision = project.saved_revision();
    let id = Uuid::parse_str("2682e7c6-fc58-5264-9499-4cdcba61b4f2").unwrap();
    let old = project.read_measurement_workbench_record(revision, id, RECORD_HASH, NOW)?;
    let band = json!({"start":{"text":"900.00","unit":"MHz"},"stop":{"text":"1.250","unit":"GHz"},
        "evidence":"declared","source_refs":[]});
    let input = json!({"expected_revision":revision,"operation":"record","draft_time_utc":old["form"]["draft_time_utc"],
        "parameters":{"name":"합성 자료 · 교정 대역 검수","reason":"제출 단위 보존 확인",
            "source":old["source"],"pin":old["pin"],"previous_record":old["record_ref"],
            "changes":{"values":{},"quantities":{"calibration.frequency_range_hz":band}}}});
    let preview = project.preview_measurement_edit(&input)?;
    assert_eq!(preview["can_apply"], true, "{}", preview["issues"]);
    let hash = preview["review_hash"].as_str().unwrap();
    let command = Uuid::new_v4();
    let file = path.join("projects/Rust/measurement-attachments").join(SPECIMEN).join("source.bin");
    let raw = fs::read(&file)?;
    let mut changed = raw.clone();
    changed[0] ^= 1;
    fs::write(&file, changed)?;
    let failure = project.apply_measurement_review(&input, hash, command);
    assert!(matches!(failure, Err(Error::Integrity(_))));
    assert_eq!(fs::read(path.join("state.json"))?, before);
    assert_eq!(project.head(), revision);
    fs::write(file, raw)?;
    let reference = project.apply_measurement_review(&input, hash, command)?;
    project.save(project.head())?;
    drop(project);

    let mut reopened = Project::open(&path)?;
    let saved = fs::read(path.join("state.json"))?;
    assert_eq!(reopened.apply_measurement_review(&input, hash, command)?, reference);
    assert_eq!(json!(reopened.saved_revision()), reference["revision_id"]);
    assert_eq!(reopened.edit_receipts().count(), count + 1);
    let updated = reopened.read_measurement_workbench_record(
        reopened.saved_revision(), serde_json::from_value(reference["id"].clone())?,
        reference["sha256"].as_str().unwrap(), NOW,
    )?;
    assert_eq!(updated["record"]["previous_record_id"], json!(id));
    assert_eq!(updated["quantity_inputs"]["calibration.frequency_range_hz"], band);
    assert_eq!(updated["quantity_inputs"]["acquisition.averages"], old["quantity_inputs"]["acquisition.averages"]);
    for key in ["pin", "source", "descriptor"]
    {
        assert_eq!(updated[key], old[key]);
    }
    for key in ["attachments", "specimen", "uncertainty", "data_class"]
    {
        assert_eq!(updated["record"][key], old["record"][key]);
    }
    for key in ["port_ids", "reference_planes", "certificate_refs"]
    {
        assert_eq!(updated["record"]["calibration"][key], old["record"]["calibration"][key]);
    }
    assert_eq!(updated["context_assessment"]["physical_acceptance"], "not_established");
    assert_eq!(updated["context_assessment"]["uncertainty_propagation"], "not_performed");
    let historical = reopened.read_measurement_workbench_record(revision, id, RECORD_HASH, NOW)?;
    assert_eq!(historical["record"], old["record"]);
    assert_eq!(historical["quantity_inputs"], old["quantity_inputs"]);
    assert_eq!(fs::read(path.join("state.json"))?, saved);
    Ok(())
}

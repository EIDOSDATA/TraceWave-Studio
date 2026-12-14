//! @brief 채택한 사본의 키가 원본과 섞이지 않고 손상된 기록을 조회로 바꾸지 않는지 검증한다.

use super::*;
use crate::archive::Receiver;
use crate::project::{STATE_FILE, external_key, recorded_fixture::open_copy};
use crate::{HistoryRequest, Project};
use std::fs;

/// @brief 원본의 현재 개정과 다른 연구 기준을 허용하되 기록의 봉인과 결과 핀을 검증한다.
#[test]
fn source_is_pinned_to_the_study_snapshot() -> Result<()>
{
    let source = Uuid::new_v4();
    let command = Uuid::new_v4();
    let revision = Uuid::new_v4();
    let response = json!({
        "study_id": Uuid::new_v4(), "index": 2, "source_revision_id": Uuid::new_v4(),
        "source_pin": {"identity_hash": "1".repeat(64), "dataset_sha256": "2".repeat(64)},
    });
    let mut record = json!({
        "id": command, "scope": "editing_copy_only", "source_project_id": source, "source_revision_id": revision,
        "snapshot": {"project_id": source, "revision_id": revision}, "study_id": response["study_id"],
        "index": response["index"], "source_pin": response["source_pin"],
    });
    record["record_hash"] = json!(canonical_hash(&record)?);
    assert_eq!(source_revision(&record, &response, command, source)?, revision);
    let mut changed = response.clone();
    changed["source_pin"]["dataset_sha256"] = json!("3".repeat(64));
    assert!(source_revision(&record, &changed, command, source).is_err());
    record["snapshot"]["revision_id"] = response["source_revision_id"].clone();
    record.as_object_mut().unwrap().remove("record_hash");
    record["record_hash"] = json!(canonical_hash(&record)?);
    assert!(source_revision(&record, &response, command, source).is_err());
    record["snapshot"]["revision_id"] = json!(revision);
    assert!(source_revision(&record, &response, command, source).is_err());
    Ok(())
}

/// @brief 앞선 후보의 계산 재사용과 미기록을 구분하고 이후 순번이나 잘못된 수치를 거절한다.
#[test]
fn calculated_candidate_is_optional_and_never_later_than_the_selected_row() -> Result<()>
{
    assert_eq!(calculated_ordinal(&json!({}), 3)?, None);
    assert_eq!(calculated_ordinal(&json!({"calculated_ordinal": null}), 3)?, None);
    assert_eq!(calculated_ordinal(&json!({"calculated_ordinal": 0}), 3)?, Some(0));
    assert_eq!(calculated_ordinal(&json!({"calculated_ordinal": 3}), 3)?, Some(3));
    for invalid in [json!(4), json!(128), json!(-1), json!(3.5), json!("0"), json!(false)]
    {
        assert!(calculated_ordinal(&json!({"calculated_ordinal": invalid}), 3).is_err());
    }
    Ok(())
}

/// @brief 기존 단위를 채택한 표시 단위로 환산하고 단위 차원 충돌을 거절한다.
#[test]
fn value_labels_keep_units_without_copying_the_reason() -> Result<()>
{
    let id = Uuid::new_v4();
    let mut before = json!({"parameters": {}});
    before["parameters"][id.to_string()] = json!({"name": "폭 입력"});
    let mut record = json!({
        "reason": "표시하지 않을 사유", "values": [{
            "id": id,
            "before": {"value_si": 0.007, "dimension": "length", "display_unit": "m", "status": "user_entered", "source_refs": []},
            "after": {"value_si": 0.006, "dimension": "length", "display_unit": "mm", "status": "user_entered", "source_refs": []},
        }],
    });
    assert_eq!(value_labels(&before, &record)?, vec![json!({
        "label": "폭 입력", "before_display": "7 mm", "after_display": "6 mm",
    })]);
    assert_eq!(record["values"][0]["before"]["display_unit"], "m");
    record["values"][0]["after"]["display_unit"] = json!("MHz");
    assert!(value_labels(&before, &record).is_err());
    Ok(())
}

/// @brief 승인된 스윕 후보를 원본과 독립된 새 편집 사본으로 게시한다.
fn publish(project: &Project) -> Result<Value>
{
    let candidate = json!({"study_id": "aa62f046-fe98-430c-b841-9c16c089c5d4", "index": 2});
    let context = project.sweep_selection_context(&candidate)?;
    let input = json!({
        "expected_revision": project.head(), "study_id": candidate["study_id"], "index": candidate["index"],
        "definition_hash": context["definition_hash"], "source_pin": context["source_pin"],
        "name": "폭 6 mm 검토 사본", "path": context["defaults"]["path"], "reason": "원본과 후보 차이 확인",
    });
    let preview = project.preview_sweep_selection(&input)?;
    assert_eq!(preview["copy_summary"]["source_revision_matches_current"], false);
    project.publish_sweep_selection(&input, preview["review_hash"].as_str().unwrap())
}

/// @brief 도착 사본을 되돌리고 저장해도 원래 등록 정보가 유지되고 잘못된 기록은 거절해야 한다.
#[test]
#[ignore = "TRACEWAVE_S40_COMPARE에 승인된 실제 파생 스윕 사본이 필요합니다."]
fn approved_copy_keeps_the_original_selection_after_undo() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let projects = root.path().join("projects");
    fs::create_dir(&projects)?;
    let source = open_copy("TRACEWAVE_S40_COMPARE", &projects, "Rust 파생 스윕",
        "550293d592b81cda3bb69e9f15b04106eaed600c2e399999a235984959e40955");
    let source_file = source.root.join(STATE_FILE);
    let original = fs::read(&source_file)?;
    let response = publish(&source)?;
    let workspace = root.path().canonicalize()?;
    let pending = Receiver::existing_storage(&workspace)?.join(format!("sweep-selection-{}.json", source.id()));
    let request: Value = serde_json::from_slice(&fs::read(&pending)?)?;
    let epoch = identity(&request["epoch"])?;
    let key = request["key"].as_str().unwrap();
    let command = identity(&request["input"]["command_id"])?;
    assert!(source.desktop_request_source().lookup_request_key(epoch, key)?["receipt"].is_null());
    let (path, _) = source.sweep_selection_copy_location()?;
    let mut copy = Project::open(&path)?;
    let reader = copy.desktop_request_source();
    let file = path.join(STATE_FILE);
    let baseline = fs::read(&file)?;
    let found = reader.lookup_request_key(epoch, key)?;
    let receipt = &found["receipt"];
    assert_eq!(found["identity"], json!(command));
    assert_eq!(receipt["kind"], "selection");
    assert_eq!(receipt["input"], json!(Uuid::new_v5(&command, b"sweep-selection-baseline")));
    assert_eq!(receipt["revision"], response["revision_id"]);
    assert_eq!(receipt["canonical"], response["revision_hash"]);
    assert_eq!(receipt["source_project"], json!(source.id()));
    assert_eq!(receipt["source_revision"], "7fe09e60-24f1-4f49-9840-f7d325374974");
    assert_ne!(receipt["source_revision"], response["source_revision_id"]);
    assert_eq!(receipt["study"], response["study_id"]);
    assert_eq!(receipt["index"], 2);
    assert_eq!(receipt["calculated_ordinal"], 2);
    assert_eq!(receipt["changes"], 1);
    assert_eq!(receipt["values"], json!([{"label": "폭 입력", "before_display": "7 mm", "after_display": "6 mm"}]));
    assert!(receipt["record_hash"].as_str().is_some_and(valid_digest));
    assert!(!found.to_string().contains(key));
    assert!(receipt.get("path").is_none());
    assert_eq!(reader.lookup_request_id(command)?["receipt"]["kind"], "edit");
    assert_eq!(fs::read(&file)?, baseline);

    let undo = copy.undo(&HistoryRequest
    {
        request_key: Uuid::new_v4(), command_id: Uuid::new_v4(), expected_revision: copy.head(),
    })?;
    copy.save(undo.new_revision)?;
    drop(copy);
    let saved = fs::read(&file)?;
    let later = reader.lookup_request_key(epoch, key)?;
    assert_eq!(later["saved"], json!(undo.new_revision));
    assert_eq!(later["receipt"], *receipt);
    assert_eq!(fs::read(&file)?, saved);
    let lookup = external_key(epoch, key)?.to_string();
    for (field, invalid) in [
        ("new_project_id", json!(source.id())), ("revision_id", json!(undo.new_revision)),
        ("revision_hash", json!("0".repeat(64))), ("index", json!(5)), ("scope", json!("other")),
    ]
    {
        let mut data: Value = serde_json::from_slice(&saved)?;
        data["selection_receipts"][&lookup]["response"][field] = invalid;
        let damaged = serde_json::to_vec(&data)?;
        fs::write(&file, &damaged)?;
        assert!(matches!(reader.lookup_request_key(epoch, key), Err(Error::Integrity(_))));
        assert_eq!(fs::read(&file)?, damaged);
    }
    fs::write(&file, &saved)?;
    let admitted = path.join("revisions").join(identity(&receipt["revision"])?.to_string()).join("project.json");
    let mut damaged = fs::read(&admitted)?;
    damaged.push(b' ');
    fs::write(&admitted, &damaged)?;
    assert!(matches!(reader.lookup_request_key(epoch, key), Err(Error::Integrity(_))));
    assert_eq!(fs::read(admitted)?, damaged);
    assert_eq!(fs::read(file)?, saved);
    assert_eq!(fs::read(source_file)?, original);
    assert_eq!(fs::read_dir(projects)?.count(), 2);
    Ok(())
}

//! @brief 검증 캠페인의 최초 접수, 개별 작업, 판정 이력과 최종 상태를 독립 프로젝트에서 대조한다.

use crate::project::{RfValidationRequest, STATE_FILE, external_key};
use crate::{Error, Project, Result, canonical_hash};
use serde_json::{Value, json};
use std::{fs, path::Path};
use uuid::Uuid;

mod damaged;
mod recorded;

const CREATE: &str = "  검증 등록  ";
const ASSESS: &str = "  첫 평가  ";
const CANCEL: &str = "  검증 취소  ";
const NAME: &str = "고정 PEC 사례";

/// @brief 공개 요청과 같은 프로젝트·동작·입력 해시로 요청을 접수한다.
fn send(project: &mut Project, epoch: Uuid, key: &str, method: &str, input: &Value,
    engine: Option<&Path>, now: i64) -> Result<Value>
{
    let digest = canonical_hash(&json!({"method":method, "context":{"project_id":project.id()}, "input":input}))?;
    let request = RfValidationRequest {epoch, key, digest, input};
    project.rf_validation_mutate(method, request, engine, false, now)
}

/// @brief PCB 입력이 없는 항등 좌표계 프로젝트에서 검토 당시의 기준과 접수 응답을 함께 남긴다.
fn campaign(path: &Path, engine: Option<&Path>) -> Result<(Project, Uuid, Uuid, Value, Value)>
{
    let document = json!({
        "schema_version":"rfad.project/0.6", "project_id":Uuid::new_v4(), "revision_id":Uuid::new_v4(),
        "parent_revision_ids":[], "metadata":{"name":"독립 검증 프로젝트"},
        "frames":{"world":{"handedness":"right", "translation_si":[0.0, 0.0, 0.0],
            "rotation":[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]}}
    });
    let mut project = Project::create(path, &document)?;
    let epoch = project.issue_epoch(100)?.id;
    let mut input = json!({"expected_revision":project.head(), "name":NAME});
    let preview = project.rf_validation_read("rf.validation.preview", &input, engine, 101)?;
    input["review_hash"] = preview["review_hash"].clone();
    let created = send(&mut project, epoch, CREATE, "rf.validation.create", &input, engine, 102)?;
    let id = serde_json::from_value(created["validation_id"].clone())?;
    Ok((project, epoch, id, preview, created))
}

/// @brief 두 판정과 취소를 거쳐도 원래 응답과 고정 기준을 그대로 조회하고 재열기 뒤 재전송한다.
#[test]
fn replay_and_lookup_keep_original_responses_and_report_order() -> Result<()>
{
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("판정 이력");
    let (mut project, epoch, id, preview, created) = campaign(&path, None)?;
    let reader = project.desktop_request_source();
    let first = reader.lookup_request_id(id)?;
    let receipt = &first["receipt"];
    assert_eq!(first["identity"], json!(id));
    assert_eq!(receipt["kind"], "rf");
    assert_eq!(receipt["action"], "create");
    assert_eq!(receipt["state"], "plan");
    assert_eq!(receipt["cancelled"], false);
    assert_eq!(receipt["name"], NAME);
    assert_eq!(receipt["input"], first["saved"]);
    assert_eq!(receipt["snapshot"], created["snapshot"]["snapshot_id"]);
    assert_eq!(receipt["canonical"], created["snapshot"]["content_hash"]);
    assert_eq!(receipt["definition_sha"], created["plan_hash"]);
    assert_eq!(receipt["review_hash"], preview["review_hash"]);
    assert_eq!(receipt["criteria"], preview["definition"]["criteria"]);
    assert_eq!(receipt["case_count"], 9);
    assert_eq!(receipt["blocked_count"], 6);
    assert_eq!(receipt["jobs"], json!([]));
    assert_eq!(receipt["reports"], json!([]));
    let input = json!({"validation_id":id});
    let earlier = send(&mut project, epoch, ASSESS, "rf.validation.assess", &input, None, 103)?;
    assert_eq!(reader.lookup_request_id(id)?["receipt"]["state"], "recorded");
    let later = send(&mut project, epoch, "다음 평가", "rf.validation.assess", &input, None, 104)?;
    assert_ne!(earlier["report_id"], later["report_id"]);
    let cancel = send(&mut project, epoch, CANCEL, "rf.validation.cancel", &input, None, 105)?;
    let file = path.join(STATE_FILE);
    let before = fs::read(&file)?;
    drop(project);
    let mut reopened = Project::open(&path)?;
    let reader = reopened.desktop_request_source();
    let latest = reader.lookup_request_id(id)?;
    assert_eq!(latest, reader.lookup_request_key(epoch, CREATE)?);
    assert_eq!(latest["saved"], first["saved"]);
    assert_eq!(latest["head"], first["head"]);
    assert_eq!(latest["receipt"]["criteria"], receipt["criteria"]);
    let register = json!({"expected_revision":first["head"], "name":NAME, "review_hash":preview["review_hash"]});
    for (key, action, request, expected) in [
        (CREATE, "create", &register, &created),
        (ASSESS, "assess", &input, &earlier),
        ("다음 평가", "assess", &input, &later),
        (CANCEL, "cancel", &input, &cancel),
    ]
    {
        let result = reader.lookup_request_key(epoch, key)?;
        assert_eq!(result["identity"], json!(id));
        let item = &result["receipt"];
        assert_eq!(item["action"], action);
        assert_eq!(&item["response"], expected);
        assert_eq!(item["controls"], 4);
        assert_eq!(item["state"], "cancelled");
        assert_eq!(item["cancelled"], true);
        assert_eq!(item["reports"], latest["receipt"]["reports"]);
        assert!(!result.to_string().contains(key));
        assert!(!result.to_string().contains(&external_key(epoch, key)?.to_string()));
        let method = format!("rf.validation.{action}");
        assert_eq!(&send(&mut reopened, epoch, key, &method, request, None, 106)?, expected);
    }
    let reports = latest["receipt"]["reports"].as_array().unwrap();
    assert_eq!(reports.len(), 2);
    for (row, original) in reports.iter().zip([earlier, later])
    {
        assert_eq!(row["report_id"], original["report_id"]);
        assert_eq!(row["assessment_hash"], original["assessment_hash"]);
        assert_eq!(row["created_at"], original["created_at"]);
        assert_eq!(row["status"], "partial_evidence");
        assert_eq!(row["independent_reference"], "not_established");
        assert_eq!(row["mesh"], "not_established");
        assert_eq!(row["measurement"], "unknown");
    }
    assert!(reader.lookup_request_key(epoch, ASSESS.trim())?["receipt"].is_null());
    assert!(reader.lookup_request_key(Uuid::new_v4(), ASSESS)?["receipt"].is_null());
    assert!(matches!(send(&mut reopened, epoch, ASSESS, "rf.validation.cancel", &input, None, 107), Err(Error::Conflict(_))));
    assert_eq!(reopened.snapshots().count(), 1);
    assert_eq!(reopened.revision_ids().count(), 1);
    assert_eq!(fs::read(file)?, before);
    Ok(())
}

/// @brief 실행기 식별용 파일로 계획만 대기시킨 뒤 취소한다. 해석기나 네이티브 작업자를 실행하지 않는다.
#[test]
fn advancing_a_campaign_has_a_separate_job_receipt() -> Result<()>
{
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("계획 취소");
    let suffix = std::env::consts::EXE_SUFFIX;
    let engine = directory.path().join(format!("openEMS{suffix}"));
    fs::write(&engine, b"openEMS fixture identity")?;
    fs::write(directory.path().join(format!("nf2ff{suffix}")), b"nf2ff fixture identity")?;
    let (mut project, epoch, id, _, _) = campaign(&path, Some(&engine))?;
    let reader = project.desktop_request_source();
    let input = json!({"validation_id":id, "case_id":"dipole-1", "phase":"plan"});
    let advance = send(&mut project, epoch, "첫 계획", "rf.validation.advance", &input, Some(&engine), 103)?;
    let job: Uuid = serde_json::from_value(advance["job_id"].clone())?;
    let queued = reader.lookup_request_key(epoch, "첫 계획")?;
    assert_eq!(queued, reader.lookup_request_id(job)?);
    assert_eq!(queued["receipt"]["kind"], "job");
    assert_eq!(queued["receipt"]["state"], "queued");
    let running = reader.lookup_request_id(id)?;
    assert_eq!(running["receipt"]["state"], "running");
    assert_eq!(running["receipt"]["jobs"][0]["job_id"], json!(job));
    assert_eq!(running["receipt"]["jobs"][0]["state"], "queued");
    let cancel = json!({"validation_id":id});
    send(&mut project, epoch, CANCEL, "rf.validation.cancel", &cancel, Some(&engine), 104)?;
    let file = path.join(STATE_FILE);
    let before = fs::read(&file)?;
    let receipt = &reader.lookup_request_key(epoch, CANCEL)?["receipt"];
    assert_eq!(receipt["controls"], 2);
    assert_eq!(receipt["state"], "cancelled");
    assert_eq!(receipt["reports"], json!([]));
    assert_eq!(receipt["jobs"].as_array().unwrap().len(), 1);
    assert_eq!(receipt["jobs"][0]["job_id"], json!(job));
    assert_eq!(receipt["jobs"][0]["case_id"], "dipole-1");
    assert_eq!(receipt["jobs"][0]["phase"], "plan");
    assert_eq!(receipt["jobs"][0]["state"], "cancelled");
    assert_eq!(reader.lookup_request_id(job)?["receipt"]["state"], "cancelled");
    assert_eq!(send(&mut project, epoch, "첫 계획", "rf.validation.advance", &input, Some(&engine), 105)?, advance);
    assert_eq!(fs::read(file)?, before);
    Ok(())
}

//! @brief RF 캠페인의 계획을 실제로 접수하고 실행 전후의 두 식별자와 원문 귀속을 대조한다.

use crate::project::{RfValidationRequest, STATE_FILE};
use crate::{Project, Result, canonical_hash};
use serde_json::{Value, json};
use std::{fs, path::Path};
use uuid::Uuid;

mod history;
mod recorded;
mod reference;

/// @brief 실행기 식별에만 쓰는 두 파일을 만들고, 두 번째 격자의 계획을 실행하지 않은 채 대기시킨다.
fn queued(root: &Path) -> Result<(Project, Uuid, Uuid)>
{
    let suffix = std::env::consts::EXE_SUFFIX;
    let engine = root.join(format!("openEMS{suffix}"));
    fs::write(&engine, b"openEMS test identity")?;
    fs::write(root.join(format!("nf2ff{suffix}")), b"nf2ff test identity")?;
    let document = json!({
        "schema_version":"rfad.project/0.6", "project_id":Uuid::new_v4(), "revision_id":Uuid::new_v4(),
        "parent_revision_ids":[], "metadata":{"name":"원본 설계"},
        "frames":{"world":{"handedness":"right", "translation_si":[0.0, 0.0, 0.0],
            "rotation":[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]}}
    });
    let mut project = Project::create(&root.join("계획 단계"), &document)?;
    let epoch = project.issue_epoch(100)?.id;
    let mut input = json!({"expected_revision":project.head(), "name":"  동일한 이름  "});
    let preview = project.rf_validation_read("rf.validation.preview", &input, Some(&engine), 101)?;
    input["review_hash"] = preview["review_hash"].clone();
    let mut send = |method: &str, input: &Value, now: i64| -> Result<Value>
    {
        let digest = canonical_hash(&json!({"method":method, "context":{"project_id":project.id()}, "input":input}))?;
        let request = RfValidationRequest {epoch, key:method, digest, input};
        project.rf_validation_mutate(method, request, Some(&engine), false, now)
    };
    let create = send("rf.validation.create", &input, 102)?;
    let selection = json!({"validation_id":create["validation_id"], "case_id":"dipole-2", "phase":"plan"});
    let ack = send("rf.validation.advance", &selection, 103)?;
    let campaign = serde_json::from_value(create["validation_id"].clone())?;
    let job = serde_json::from_value(ack["job_id"].clone())?;
    Ok((project, campaign, job))
}

/// @brief 작업과 실행은 서로 대체할 수 없으며 등록한 이름의 앞뒤 공백도 보존한다.
#[test]
fn plan_keeps_distinct_job_and_run_identifiers() -> Result<()>
{
    let directory = tempfile::tempdir()?;
    let (project, campaign, job) = queued(directory.path())?;
    let file = project.root.join(STATE_FILE);
    let before = fs::read(&file)?;
    let run = project.state.jobs.values().find(|entry| entry.id == job).unwrap().run_id;
    let source = project.desktop_rf_job(job)?.unwrap();
    assert_eq!(source.campaign, campaign);
    assert_eq!(source.name, "  동일한 이름  ");
    assert_eq!(source.case_id, "dipole-2");
    assert_eq!(source.grid_mm, 2.5);
    assert_eq!(source.phase, "plan");
    assert_eq!(source.revision, project.head());
    assert_eq!((source.job, source.run), (job, run));
    assert_eq!(project.desktop_rf_run(run)?, Some(source));
    assert!(project.desktop_rf_run(job)?.is_none());
    assert!(project.desktop_rf_job(run)?.is_none());
    assert!(project.desktop_rf_run(campaign)?.is_none());
    assert!(project.desktop_rf_job(campaign)?.is_none());
    assert_eq!(fs::read(file)?, before);
    Ok(())
}

/// @brief 중복 소유자·중복 작업과 바뀐 요청을 일반 해석으로 잘못 표시하지 않는다.
#[test]
fn ambiguous_ownership_and_altered_input_are_rejected() -> Result<()>
{
    let directory = tempfile::tempdir()?;
    let (mut project, campaign, job) = queued(directory.path())?;
    let key = *project.state.jobs.keys().next().unwrap();
    let initial = project.state.jobs[&key].clone();
    let run = initial.run_id;
    let rejected = |project: &Project|
    {
        assert!(project.desktop_rf_job(job).is_err());
        assert!(project.desktop_rf_run(run).is_err());
    };
    let registration = project.state.rf_validations.remove(&campaign).unwrap();
    rejected(&project);
    project.state.rf_validations.insert(campaign, registration);
    let other = Uuid::new_v4();
    let mut duplicate = project.state.rf_validations[&campaign].clone();
    duplicate.id = other;
    project.state.rf_validations.insert(other, duplicate);
    rejected(&project);
    project.state.rf_validations.remove(&other);
    project.state.jobs.insert(other, initial.clone());
    rejected(&project);
    project.state.jobs.remove(&other);
    project.state.jobs.get_mut(&key).unwrap().request_digest = "0".repeat(64);
    rejected(&project);
    project.state.jobs.insert(key, initial);
    project.state.rf_validations.get_mut(&campaign).unwrap().snapshot["revision_id"] = json!(Uuid::new_v4());
    rejected(&project);
    Ok(())
}

/// @brief 정의 파일 손상을 같은 길이로 재현하고 복원 뒤 동일한 출처를 읽는다.
#[test]
fn damaged_definition_cannot_turn_a_campaign_into_a_design_result() -> Result<()>
{
    let directory = tempfile::tempdir()?;
    let (project, campaign, job) = queued(directory.path())?;
    let source = project.desktop_rf_job(job)?.unwrap();
    let file = project.root.join("projects/계획 단계/rf-validations").join(campaign.to_string()).join("definition.json");
    let original = fs::read(&file)?;
    let mut damaged = original.clone();
    damaged[0] ^= 1;
    fs::write(&file, &damaged)?;
    assert!(project.desktop_rf_job(job).is_err());
    assert!(project.desktop_rf_run(source.run).is_err());
    assert_eq!(fs::read(&file)?, damaged);
    fs::write(&file, original)?;
    assert_eq!(project.desktop_rf_run(source.run)?, Some(source));
    Ok(())
}

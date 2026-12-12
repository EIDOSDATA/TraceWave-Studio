//! @brief 로그와 진단의 실행 입력 개정 및 원문 공개 범위를 확인한다.

use super::*;
use crate::canonical::canonical_bytes;
use crate::jobs::JobRequest;
use std::fs;

mod recorded;

/// @brief 개정이 직접 기록되지 않은 공개 준비·실행 작업을 대기 상태에서 끝낸다.
fn queue_and_cancel(project: &mut Project, operation: Operation, now: i64) -> Result<Uuid>
{
    let epoch = project.issue_epoch(now)?.id;
    let receipt = project.admit_job(JobRequest
    {
        epoch,
        key: format!("진단 접수 {now}"),
        digest: canonical_hash(&json!(operation))?,
        expected: None,
        operation,
    }, now)?;
    let id = serde_json::from_value(receipt["job_id"].clone())?;
    let reason = "외부 비공개 사유";
    let digest = canonical_hash(&json!({"job_id":id, "reason":reason}))?;
    project.cancel_job(epoch, &format!("진단 취소 {now}"), digest, id, reason, now + 1)?;
    Ok(id)
}

/// @brief 작업별 봉인 계획만 사용하고 원문이 변하면 현재 개정으로 대체하거나 이전 조회값을 쓰지 않는다.
#[test]
fn events_and_diagnostics_bind_only_to_their_own_sealed_plan() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let path = folder.path().join("해석 로그 검토");
    let revision = Uuid::new_v4();
    let document = json!({
        "schema_version":"rfad.project/0.6", "project_id":Uuid::new_v4(), "revision_id":revision,
        "parent_revision_ids":[], "metadata":{"name":"독립 로그"}
    });
    let mut project = Project::create(&path, &document)?;
    let plan = json!({"plan_id":Uuid::new_v4(), "snapshot":{"project_id":project.id(), "revision_id":revision}});
    let directory = project.solver_folder(Uuid::new_v4())?;
    let raw = canonical_bytes(&plan)?;
    let artifact = project.seal_solver_file(&directory, "analysis-plan.json", &raw)?;
    let analysis = json!({"artifact":artifact, "plan_id":plan["plan_id"], "content_hash":canonical_hash(&plan)?});
    let prepared_id = Uuid::new_v4();
    let prepared = json!({"prepared_plan_id":prepared_id, "snapshot":plan["snapshot"], "analysis_plan":analysis});
    let prepared_file = project.seal_solver_file(&directory, "prepared-plan.json", &canonical_bytes(&prepared)?)?;
    let reference = json!({
        "prepared_plan_id":prepared_id, "content_hash":canonical_hash(&prepared)?, "artifact":prepared_file
    });
    let preparation = queue_and_cancel(&mut project, Operation::SolverPrepare
    {
        analysis_plan: analysis, prepared_id, budget_seconds: 10.0,
    }, 100)?;
    let execution = queue_and_cancel(&mut project, Operation::SolverRun
    {
        prepared_plan: reference, budget_seconds: 10.0, raw_result_id: None,
    }, 110)?;
    drop(project);

    let project = Project::open(&path)?;
    let state = fs::read(path.join("state.json"))?;
    let events = project.desktop_job_events();
    assert_eq!(events.len(), 6);
    assert_eq!(project.desktop_event_preview(0), Vec::<Value>::new());
    assert_eq!(project.desktop_event_preview(2), events[..2]);
    assert_eq!(events[0]["job_id"], json!(execution));
    assert_eq!(events[0]["seq"], 3);
    assert_eq!(events[1]["seq"], 2);
    assert_eq!(events[1]["reason"], "별도 취소 사유 기록");
    assert!(events.iter().all(|event| event["revision"] == json!(revision)));
    assert!(!json!(events).to_string().contains("외부 비공개 사유"));
    for id in [preparation, execution]
    {
        let original = project.job_status(id, 0)?;
        assert_eq!(original["events"][1]["reason"], "외부 비공개 사유");
        let review = project.prepare_desktop_job_diagnostics(id)?;
        let diagnostic: Value = serde_json::from_str(review.content())?;
        assert_eq!(diagnostic["job"]["input_revision"], json!(revision));
        assert_eq!(diagnostic["events"][1]["reason_recorded"], true);
        assert!(!review.content().contains("외부 비공개 사유"));
    }
    let file = path.join(artifact["uri"].as_str().unwrap());
    let mut changed = raw.clone();
    changed[0] = b' ';
    fs::write(&file, changed)?;
    for event in project.desktop_job_events()
    {
        if event["job_id"] == json!(preparation)
        {
            assert!(event["revision"].is_null());
        }
        else
        {
            assert_eq!(event["revision"], json!(revision));
        }
    }
    let review = project.prepare_desktop_job_diagnostics(preparation)?;
    let diagnostic: Value = serde_json::from_str(review.content())?;
    assert!(diagnostic["job"]["input_revision"].is_null());
    fs::write(&file, raw)?;
    assert_eq!(project.desktop_job_events(), events);
    assert_eq!(fs::read(path.join("state.json"))?, state);
    Ok(())
}

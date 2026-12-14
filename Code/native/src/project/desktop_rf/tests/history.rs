//! @brief 저장 개정의 실제 실행과 과거 개정의 게시 작업을 별도로 고른다.

use super::*;
use crate::jobs::{Job, Operation};

/// @brief 임시 사본의 메모리에만 일반 실행 이벤트를 넣는다. 완료했어도 게시 기록이 없을 수 있다.
pub(super) fn design(project: &mut Project, revision: Uuid, now: i64, state: &str, published: bool) -> Uuid
{
    let operation = Operation::SolverRun
    {
        prepared_plan: json!({}),
        budget_seconds: 90.0,
        raw_result_id: None,
    };
    let mut job = Job::accept("1".repeat(64), Some(revision), operation, now);
    let id = job.id;
    let extra = published.then(|| ("operation_result", json!({
        "artifact_id":job.run_id, "normalized_result":{}, "snapshot":{"revision_id":revision}
    })));
    job.add_event(state, now + 1, extra);
    project.state.jobs.insert(Uuid::new_v4(), job);
    id
}

/// @brief 같은 개정에 더 최근 계획·준비 작업이 있어도 활성 실행, 최근 실패 순으로 확인한다.
#[test]
fn current_design_skips_plans_and_preparations_without_hiding_failures() -> Result<()>
{
    let directory = tempfile::tempdir()?;
    let (mut project, _, _) = queued(directory.path())?;
    let saved = project.head();
    assert!(!project.desktop_has_solver_runs());
    assert!(project.desktop_rf_attempts()?.is_empty());
    assert!(project.desktop_design_attempt(saved)?.is_none());
    design(&mut project, saved, 90, "completed", true);
    let failed = design(&mut project, saved, 96, "failed", false);
    assert!(project.desktop_has_solver_runs());
    let prepare = Operation::SolverPrepare
    {
        analysis_plan: json!({}),
        prepared_id: Uuid::new_v4(),
        budget_seconds: 90.0,
    };
    project.state.jobs.insert(Uuid::new_v4(), Job::accept("2".repeat(64), Some(saved), prepare, 104));
    assert!(!project.desktop_solver_attempt(Some(saved)).unwrap().is_run);
    let attempt = project.desktop_design_attempt(saved)?.unwrap();
    assert_eq!(attempt.job, failed);
    assert_eq!(attempt.state, "failed");
    assert!(attempt.is_run && !attempt.active);
    let active = design(&mut project, saved, 92, "running", false);
    let attempt = project.desktop_design_attempt(saved)?.unwrap();
    assert_eq!(attempt.job, active);
    assert!(attempt.is_run && attempt.active);
    assert!(project.desktop_past_design_attempt(saved)?.is_none());
    assert!(project.desktop_rf_attempts()?.is_empty());
    Ok(())
}

/// @brief 과거 개정은 완료와 게시를 모두 확인하고 접수 시각이 같으면 작업 목록과 같은 순서로 선택한다.
#[test]
fn past_design_requires_a_published_run_on_a_different_revision() -> Result<()>
{
    let directory = tempfile::tempdir()?;
    let (mut project, _, _) = queued(directory.path())?;
    let saved = project.head();
    let past = Uuid::new_v4();
    design(&mut project, saved, 100, "completed", true);
    design(&mut project, past, 98, "completed", false);
    design(&mut project, past, 96, "interrupted", false);
    assert!(project.desktop_past_design_attempt(saved)?.is_none());
    let first = design(&mut project, past, 94, "completed", true);
    let second = design(&mut project, past, 94, "completed", true);
    let attempt = project.desktop_past_design_attempt(saved)?.unwrap();
    assert_eq!(attempt.job, first.min(second));
    assert_eq!(attempt.revision, Some(past));
    assert_eq!(attempt.state, "completed");
    assert!(attempt.is_run && !attempt.active);
    Ok(())
}

/// @brief 캠페인 없이 공개 요청으로 만든 고정 참조의 취소와 게시를 설계 종료로 추정하지 않는다.
#[test]
fn standalone_reference_has_no_design_or_campaign_owner() -> Result<()>
{
    let directory = tempfile::tempdir()?;
    let (mut project, _, _) = queued(directory.path())?;
    let saved = project.head();
    let plan_id = Uuid::new_v4();
    let prepared_id = Uuid::new_v4();
    let plan = Operation::SolverPlan
    {
        plan: json!({"plan_id":plan_id,"analysis_profile":crate::solver::NATIVE_REFERENCE_PROFILE}),
    };
    let prepare = Operation::SolverPrepare
    {
        analysis_plan: json!({"plan_id":plan_id}),
        prepared_id,
        budget_seconds: 90.0,
    };
    let run = Operation::SolverRun
    {
        prepared_plan: json!({"prepared_plan_id":prepared_id}),
        budget_seconds: 90.0,
        raw_result_id: None,
    };
    project.state.jobs.insert(Uuid::new_v4(), Job::accept("3".repeat(64), Some(saved), plan, 91));
    project.state.jobs.insert(Uuid::new_v4(), Job::accept("4".repeat(64), Some(saved), prepare, 92));
    let mut cancelled = Job::accept("5".repeat(64), Some(saved), run, 93);
    cancelled.add_event("cancelled", 94, None);
    project.state.jobs.insert(Uuid::new_v4(), cancelled);
    let id = design(&mut project, saved, 95, "completed", true);
    let published = project.state.jobs.values_mut().find(|job| job.id == id).unwrap();
    published.events.last_mut().unwrap()["operation_result"]["profile"] = json!(crate::solver::NATIVE_REFERENCE_PROFILE);
    assert!(project.desktop_design_attempt(saved)?.is_none());
    assert!(project.desktop_past_design_attempt(Uuid::new_v4())?.is_none());
    assert!(project.desktop_rf_attempts()?.is_empty());
    Ok(())
}

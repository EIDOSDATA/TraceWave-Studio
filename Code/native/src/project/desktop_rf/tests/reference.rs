//! @brief 캠페인에 속하지 않는 참조 계획은 원본 개정이 같아도 별도 작업으로 확인한다.

use super::*;
use crate::jobs::{Job, Operation};

/// @brief 등록을 잃은 검증 작업은 원문 입력이 정상이어도 단독 참조로 바꾸지 않는다.
#[test]
fn orphaned_campaign_is_never_a_standalone_reference() -> Result<()>
{
    let directory = tempfile::tempdir()?;
    let (mut project, campaign, job) = queued(directory.path())?;
    let source = project.desktop_reference_job(job)?.unwrap();
    assert_eq!(source.campaign, Some(campaign));
    assert_eq!(source.name, "  동일한 이름  ");
    assert_eq!(project.desktop_reference_run(source.run)?.as_ref(), Some(&source));
    project.state.rf_validations.clear();
    assert!(project.desktop_reference_job(job).is_err());
    assert!(project.desktop_reference_run(source.run).is_err());
    Ok(())
}

/// @brief 이미 봉인한 빈 설계로 직접 요청한 계획은 격자와 입력 개정을 검증하고 일반 실행을 가리지 않는다.
#[test]
fn a_direct_plan_keeps_its_own_identifier_and_rejects_grid_substitution() -> Result<()>
{
    let directory = tempfile::tempdir()?;
    let (mut project, _, _) = queued(directory.path())?;
    let saved = project.head();
    let mut operation = project.state.jobs.values().next().unwrap().operation.clone();
    let Operation::SolverPlan { plan } = &mut operation else
    {
        panic!("검수 계획을 찾을 수 없습니다.");
    };
    plan["plan_id"] = json!(Uuid::new_v4());
    let job = Job::accept("a".repeat(64), Some(saved), operation, 105);
    let (id, run, key) = (job.id, job.run_id, Uuid::new_v4());
    project.state.jobs.insert(key, job);
    let source = project.desktop_reference_job(id)?.unwrap();
    assert_eq!((source.job, source.run, source.revision), (id, run, saved));
    assert_eq!(source.phase, "plan");
    assert_eq!(source.grid_mm, 2.5);
    assert!(source.campaign.is_none());
    assert!(project.desktop_rf_job(id)?.is_none());
    assert_eq!(project.desktop_reference_run(run)?, Some(source));
    let design = history::design(&mut project, saved, 106, "failed", false);
    assert!(project.desktop_reference_job(design)?.is_none());
    if let Operation::SolverPlan { plan } = &mut project.state.jobs.get_mut(&key).unwrap().operation
    {
        plan["case"]["mesh"]["interior_grid_mm"] = json!(3.0);
    }
    assert!(project.desktop_reference_job(id).is_err());
    assert!(project.desktop_reference_run(run).is_err());
    Ok(())
}

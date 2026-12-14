//! @brief 개별 이벤트의 원래 작업·실행·개정과 참조 출처를 작업표 및 진단 원문과 대조한다.

use super::super::{history::design, queued};
use super::*;
use std::cmp::Reverse;

/// @brief 같은 초에 여러 작업과 상태 변경이 겹쳐도 접수 순서와 작업별 순번으로 구분한다.
fn timeline(project: &Project) -> Result<Vec<Value>>
{
    let file = project.root.join(STATE_FILE);
    let before = fs::read(&file)?;
    let mut diagnostics = Vec::new();
    for job in project.state.jobs.values()
    {
        diagnostics.push((job.id, project.prepare_desktop_job_diagnostics(job.id)?));
    }
    let rows = project.desktop_job_list();
    let events = project.desktop_job_events();
    let mut expected = Vec::new();
    for job in project.state.jobs.values()
    {
        for raw in &job.events
        {
            expected.push((job, raw));
        }
    }
    expected.sort_by_key(|(job, raw)|
    {
        (Reverse(raw["timestamp"].as_i64().unwrap()), Reverse(job.accepted_at),
            job.id, Reverse(raw["seq"].as_u64().unwrap()))
    });
    assert_eq!(events.len(), expected.len());
    for (event, (job, raw)) in events.iter().zip(expected)
    {
        let row = rows.iter().find(|row| row["id"] == json!(job.id)).unwrap();
        assert_eq!(event["job_id"], row["id"]);
        assert_eq!(event["run_id"], json!(job.run_id));
        assert_eq!(event["run_id"], row["run_id"]);
        assert_eq!(event["scope"], row["title"]);
        assert_eq!(event["revision"], row["revision"]);
        assert_eq!(event.get("reference"), row.get("reference"));
        assert_eq!(event["seq"], raw["seq"]);
        assert_eq!(event["state"], raw["state"]);
        assert_eq!(event["phase"], raw["phase"]);
        assert_eq!(event["error"]["code"], raw["error"]["code"]);
    }
    for limit in [0, 1, 2, events.len() / 2, events.len(), events.len() + 1]
    {
        assert_eq!(project.desktop_event_preview(limit), events[..limit.min(events.len())]);
    }
    for (id, original) in diagnostics
    {
        let current = project.prepare_desktop_job_diagnostics(id)?;
        assert_eq!(current.content(), original.content());
        let report: Value = serde_json::from_str(current.content())?;
        assert_eq!(report["schema"], "tracewave.desktop-diagnostics/0.1");
        assert_eq!(report["job"]["job_id"], json!(id));
        assert!(report["job"].get("reference").is_none());
        assert!(report["events"].as_array().unwrap().iter().all(|event| event.get("reference").is_none()));
    }
    assert_eq!(fs::read(file)?, before);
    Ok(events)
}

/// @brief 같은 개정과 접수 시각을 공유하는 설계 실행에는 검증 계획의 출처가 붙지 않는다.
#[test]
fn design_events_stay_separate_from_a_concurrent_campaign() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let (mut project, campaign, plan) = queued(root.path())?;
    let revision = project.head();
    let run = design(&mut project, revision, 103, "completed", true);
    let events = timeline(&project)?;
    assert_eq!(events.len(), 3);
    for event in events
    {
        if event["job_id"] == json!(plan)
        {
            assert_eq!(event["reference"]["campaign"], json!(campaign));
            assert_eq!(event["reference"]["phase"], "plan");
        }
        else
        {
            assert_eq!(event["job_id"], json!(run));
            assert!(event.get("reference").is_none());
        }
    }
    Ok(())
}

/// @brief 취소·실패 뒤에도 기존 완료 작업과 새 작업의 중간 이벤트까지 원래 격자를 유지한다.
#[test]
#[ignore = "TRACEWAVE_D53_STOP 아래 단독 참조 취소 및 실패 원문이 필요합니다."]
fn standalone_events_keep_completed_cancelled_and_failed_jobs() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let project = open_copy("TRACEWAVE_D53_STOP", root.path(), "독립 네이티브 프로젝트",
        "a035c62790f7c05c60089a0e2c71184a668256c4883ddfab6a3bcf7060fda464");
    let events = timeline(&project)?;
    for (id, phase, state) in [
        ("600ec098-9b7c-44af-a86b-245cb9743d08", "solve", "completed"),
        ("a0751703-fbc2-458d-9ef2-216e43199745", "solve", "cancelled"),
        ("6b59d6df-900a-4bc3-b61c-10baeb69948c", "postprocess", "failed"),
    ]
    {
        let history = events.iter().filter(|event| event["job_id"] == id).collect::<Vec<_>>();
        assert!(history.len() > 1);
        assert_eq!(history[0]["state"], state);
        for event in history
        {
            assert_eq!(event["reference"]["kind"], "standalone");
            assert_eq!(event["reference"]["phase"], phase);
            assert_eq!(event["reference"]["grid_mm"].as_f64(), Some(3.0));
            assert_eq!(event["reference"]["revision"], json!(project.head()));
        }
    }
    Ok(())
}

/// @brief 세 격자에 등록된 모든 단계의 이벤트를 해당 캠페인의 작업별 출처와 대조한다.
#[test]
#[ignore = "TRACEWAVE_D62_RF 아래 full 캠페인의 원문이 필요합니다."]
fn campaign_events_preserve_the_owner_across_all_stages() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let project = copy(root.path(), "full", "f2636d200a66bf525f5d33e7c4840751b49b1e4f4f06cb7b9ccdd5eeef6ecc8c")?;
    let events = timeline(&project)?;
    let campaign = project.state.rf_validations.values().next().unwrap();
    let mut jobs = BTreeSet::new();
    for event in events
    {
        assert_eq!(event["reference"]["kind"], "campaign");
        assert_eq!(event["reference"]["campaign"], json!(campaign.id));
        assert_eq!(event["reference"]["revision"], event["revision"]);
        jobs.insert(event["job_id"].as_str().unwrap().to_owned());
    }
    assert_eq!(jobs.len(), 12);
    Ok(())
}

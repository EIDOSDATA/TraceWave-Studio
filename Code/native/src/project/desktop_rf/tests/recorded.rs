//! @brief 실제 openEMS 자료의 원래 설계 해석, 고정 기준 계산과 재후처리를 등록 당시 작업에 연결한다.

use super::*;
use crate::project::recorded_fixture::open_copy;
use std::collections::BTreeSet;

mod events;
mod history;
mod standalone;

/// @brief 검수 환경이 제공한 폴더의 상태 해시를 확인하고 독립 사본만 연다.
fn copy(root: &Path, sample: &str, sha: &str) -> Result<Project>
{
    fs::create_dir(root.join(sample))?;
    Ok(open_copy("TRACEWAVE_D62_RF", root, &format!("{sample}/독립 RF 캠페인"), sha))
}

/// @brief 원본 공개 목록에는 화면 전용 캠페인 정보나 변경된 이름이 추가되지 않는다.
fn catalog(project: &Project) -> Result<Value>
{
    project.result_sources(&json!({"kind":"solver", "offset":0, "limit":25}))
}

/// @brief 동일한 여섯 결과의 식별자·표본을 유지하며 두 경로가 같은 격자와 단계를 가리킨다.
#[test]
#[ignore = "TRACEWAVE_D62_RF 아래 full의 세 격자 해석과 재후처리 보존본이 필요합니다."]
fn all_six_runs_keep_the_same_public_catalog_and_samples() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let project = copy(root.path(), "full", "f2636d200a66bf525f5d33e7c4840751b49b1e4f4f06cb7b9ccdd5eeef6ecc8c")?;
    let file = project.root.join(STATE_FILE);
    let before = fs::read(&file)?;
    let page = catalog(&project)?;
    assert_eq!(page["total"], 6);
    let campaign = project.state.rf_validations.values().next().unwrap();
    let registered = serde_json::to_value(campaign)?;
    let mut seen = BTreeSet::new();
    for (index, mm) in [3.0, 2.5, 2.0].into_iter().enumerate()
    {
        let case = format!("dipole-{}", index + 1);
        let mut samples = None;
        for phase in ["solve", "postprocess"]
        {
            let key: Uuid = serde_json::from_value(registered["jobs"][&case][phase].clone())?;
            let job = &project.state.jobs[&key];
            let source = project.desktop_rf_job(job.id)?.unwrap();
            assert_eq!(source.job, job.id);
            assert_eq!(source.run, job.run_id);
            assert!(seen.insert(source.run));
            assert_eq!(source.name, "PEC 다이폴 세 격자 검증");
            assert_eq!(source.campaign, campaign.id);
            assert_eq!(source.case_id, case);
            assert_eq!(source.grid_mm, mm);
            assert_eq!(source.phase, phase);
            assert_eq!(source.revision, project.head());
            assert_eq!(project.desktop_rf_run(job.run_id)?, Some(source));
            let row = page["items"].as_array().unwrap().iter()
                .find(|row| row["source"]["artifact_id"] == json!(job.run_id)).unwrap();
            assert!(row["short_label"].as_str().unwrap().starts_with("해석 결과 "));
            assert_eq!(row["source_revision_id"], json!(project.head()));
            assert_eq!(row["source"], json!({"kind":"solver", "artifact_id":job.run_id}));
            let current = project.solver_samples(job.run_id)?;
            assert_eq!(current["artifact_id"], json!(job.run_id));
            assert_eq!(current["samples"].as_array().unwrap().len(), 1);
            if let Some(previous) = samples.as_ref()
            {
                assert_eq!(&current["samples"], previous);
            }
            samples = Some(current["samples"].clone());
        }
    }
    assert_eq!(seen.len(), 6);
    assert_eq!(catalog(&project)?, page);
    assert_eq!(fs::read(file)?, before);
    Ok(())
}

/// @brief 작업 수와 종료 상태가 같아도 다른 격자의 실행 키로 교환한 사본은 잘못된 출처로 처리한다.
#[test]
#[ignore = "TRACEWAVE_D62_RF 아래 full의 세 격자 해석 보존본이 필요합니다."]
fn swapping_solver_keys_across_grids_cannot_relabel_a_run() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let mut project = copy(root.path(), "full", "f2636d200a66bf525f5d33e7c4840751b49b1e4f4f06cb7b9ccdd5eeef6ecc8c")?;
    let campaign = project.state.rf_validations.values_mut().next().unwrap();
    let mut changed = serde_json::to_value(&*campaign)?;
    let first = changed["jobs"]["dipole-1"]["solve"].clone();
    let second = changed["jobs"]["dipole-2"]["solve"].clone();
    changed["jobs"]["dipole-1"]["solve"] = second;
    changed["jobs"]["dipole-2"]["solve"] = first.clone();
    *campaign = serde_json::from_value(changed)?;
    let key: Uuid = serde_json::from_value(first)?;
    let job = &project.state.jobs[&key];
    assert!(project.desktop_rf_job(job.id).is_err());
    assert!(project.desktop_rf_run(job.run_id).is_err());
    assert!(project.desktop_rf_attempts().is_err());
    assert!(project.desktop_design_attempt(project.head()).is_err());
    assert!(project.desktop_past_design_attempt(Uuid::new_v4()).is_err());
    Ok(())
}

/// @brief 첫 해석 취소는 결과를 게시하지 않는다. 별도 판정 원문이 손상돼도 취소한 해석의 귀속은 보존된다.
#[test]
#[ignore = "TRACEWAVE_D62_RF 아래 cancel의 실행 중 취소 보존본이 필요합니다."]
fn cancelled_solver_keeps_its_campaign_but_publishes_nothing() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let project = copy(root.path(), "cancel", "815287d8ba8a9bb65c3a56f5529ad01780d05d3a8291bf54b2839099a5c63c75")?;
    let file = project.root.join(STATE_FILE);
    let before = fs::read(&file)?;
    let attempt = project.desktop_solver_attempt(Some(project.head())).unwrap();
    assert_eq!(attempt.state, "cancelled");
    assert!(attempt.is_run && !attempt.active);
    let source = project.desktop_rf_job(attempt.job)?.unwrap();
    assert_eq!(source.name, "격자 검증 중단과 재확인");
    assert_eq!(source.case_id, "dipole-1");
    assert_eq!(source.phase, "solve");
    assert_eq!(source.grid_mm, 3.0);
    assert_eq!(Some(source.revision), attempt.revision);
    assert!(project.desktop_has_solver_runs());
    assert_eq!(project.desktop_rf_attempts()?.as_slice(), std::slice::from_ref(&source));
    assert!(project.desktop_design_attempt(project.head())?.is_none());
    let detail = project.desktop_job_detail(source.job)?;
    assert_eq!(detail["state"], "cancelled");
    assert!(detail["native_termination"].is_null());
    assert_eq!(catalog(&project)?["total"], 0);
    let report = &project.state.rf_validations[&source.campaign].reports[0]["artifact"];
    let path = project.root.join(report["uri"].as_str().unwrap());
    let original = fs::read(&path)?;
    fs::write(&path, b"{}")?;
    assert!(project.desktop_request_source().lookup_request_id(source.campaign).is_err());
    assert_eq!(project.desktop_rf_run(source.run)?, Some(source));
    fs::write(path, original)?;
    assert_eq!(catalog(&project)?["total"], 0);
    assert_eq!(fs::read(file)?, before);
    Ok(())
}

/// @brief 등록된 캠페인이 없는 설계의 중단 작업과 과거 9점 자료에는 검증 사례를 덧붙이지 않는다.
#[test]
#[ignore = "TRACEWAVE_S30_EMPTY 아래 과거 해석의 일반 설계 사본이 필요합니다."]
fn ordinary_solver_and_interrupted_design_keep_their_scope() -> Result<()>
{
    let root = tempfile::tempdir()?;
    fs::create_dir(root.path().join("과거 해석"))?;
    let project = open_copy("TRACEWAVE_S30_EMPTY", root.path(), "과거 해석/Rust",
        "051691d037db6df6a01cd20746ac976d467b993df25958030971a14735e57978");
    let page = catalog(&project)?;
    let attempt = project.desktop_solver_attempt(Some(project.head())).unwrap();
    assert_eq!(attempt.state, "interrupted");
    assert_eq!(project.desktop_design_attempt(project.head())?.unwrap().job, attempt.job);
    let previous = project.desktop_past_design_attempt(project.head())?.unwrap();
    assert_eq!(previous.job.to_string(), "f6da59a0-0d30-45f9-a476-4033388ee56f");
    assert_eq!(previous.revision.unwrap().to_string(), "f77d73f9-06e8-40ed-9320-530031eb4b84");
    assert!(project.desktop_rf_attempts()?.is_empty());
    assert!(project.desktop_rf_job(attempt.job)?.is_none());
    let past = &page["items"][0]["source"];
    let run = serde_json::from_value(past["artifact_id"].clone())?;
    let samples = project.solver_samples(run)?;
    assert!(project.desktop_rf_run(run)?.is_none());
    assert_eq!(project.describe_result(past)?["descriptor"]["sample_count"], 9);
    assert_eq!(project.solver_samples(run)?, samples);
    assert_eq!(catalog(&project)?, page);
    Ok(())
}

//! @brief 실제 격자별 종료 기록이 설계 작업을 가리지 않는지 검증한다.

use super::super::history::design;
use super::*;

const FULL: &str = "f2636d200a66bf525f5d33e7c4840751b49b1e4f4f06cb7b9ccdd5eeef6ecc8c";

/// @brief 접수 순서가 같은 두 재후처리는 작업 ID로 구별하고 종료값은 각 원해석과 대조한다.
#[test]
#[ignore = "TRACEWAVE_D62_RF 아래 full의 원해석과 재후처리 보존본이 필요합니다."]
fn termination_and_recordings_follow_each_verified_grid() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let project = copy(root.path(), "full", FULL)?;
    let file = project.root.join(STATE_FILE);
    let before = fs::read(&file)?;
    let runs = project.desktop_rf_attempts()?;
    let expected = [
        ("dipole-2", "postprocess", 8190, 180.48799),
        ("dipole-3", "postprocess", 7332, 229.7902248),
        ("dipole-1", "postprocess", 9087, 146.7448039),
        ("dipole-3", "solve", 7332, 229.7902248),
        ("dipole-2", "solve", 8190, 180.48799),
        ("dipole-1", "solve", 9087, 146.7448039),
    ];
    assert_eq!(runs.len(), expected.len());
    for (run, (case, phase, steps, seconds)) in runs.iter().zip(expected)
    {
        assert_eq!(run.case_id, case);
        assert_eq!(run.phase, phase);
        let detail = project.desktop_job_detail(run.job)?;
        assert_eq!(detail["state"], "completed");
        assert!(detail["native_termination_error"].is_null());
        let termination = &detail["native_termination"];
        assert_eq!(termination["reused"], phase == "postprocess");
        let rows = termination["runs"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row["state"], "end_criterion_reached");
        assert_eq!(row["excited_port"], 1);
        assert_eq!(row["timesteps"], steps);
        assert_eq!(row["max_timesteps"], 30000);
        assert_eq!(row["target_energy_ratio"].as_f64(), Some(1e-5));
        assert!((row["elapsed_seconds"].as_f64().unwrap() - seconds).abs() < 1e-9);
        let result = project.describe_result(&json!({"kind":"solver", "artifact_id":run.run}))?;
        assert_eq!(result["source_revision"]["id"], json!(run.revision));
        let views = &result["available_views"];
        assert_eq!(views["network"], true);
        assert_eq!(views["field"], false);
        assert_eq!(views["radiation"], true);
    }
    assert_eq!(fs::read(file)?, before);
    Ok(())
}

/// @brief 재후처리 사본이 남아도 원해석의 봉인이 깨지면 해당 격자의 종료값과 시간을 표시하지 않는다.
#[test]
#[ignore = "TRACEWAVE_D62_RF 아래 full의 원해석과 재후처리 보존본이 필요합니다."]
fn damaged_original_blocks_only_its_own_reused_termination() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let project = copy(root.path(), "full", FULL)?;
    let runs = project.desktop_rf_attempts()?;
    let pick = |case: &str, phase: &str|
    {
        runs.iter().find(|run| run.case_id == case && run.phase == phase).unwrap()
    };
    let original = pick("dipole-1", "solve");
    let reused = pick("dipole-1", "postprocess");
    let other = pick("dipole-2", "postprocess");
    let file = project.root.join("runs").join(original.run.to_string()).join("manifest.json");
    let before = fs::read_to_string(&file)?;
    let damaged = before.replacen("9087", "9088", 1);
    assert_ne!(damaged, before);
    fs::write(&file, &damaged)?;
    for job in [original.job, reused.job]
    {
        let detail = project.desktop_job_detail(job)?;
        assert!(detail["native_termination_error"].is_string());
        assert!(detail["native_termination"].is_null());
    }
    let intact = project.desktop_job_detail(other.job)?;
    assert_eq!(intact["native_termination"]["runs"][0]["timesteps"], 8190);
    assert_eq!(fs::read_to_string(&file)?, damaged);
    fs::write(&file, before)?;
    let restored = project.desktop_job_detail(reused.job)?;
    assert_eq!(restored["native_termination"]["runs"][0]["timesteps"], 9087);
    Ok(())
}

/// @brief 같은 입력의 더 늦은 검증 실행이 저장·과거 설계 작업을 대신하지 않는다. 소유자 유실도 구별한다.
#[test]
#[ignore = "TRACEWAVE_D62_RF 아래 full의 여섯 실행 보존본이 필요합니다."]
fn newer_rf_runs_never_replace_a_current_or_past_design_run() -> Result<()>
{
    let root = tempfile::tempdir()?;
    let mut project = copy(root.path(), "full", FULL)?;
    let saved = project.head();
    let other = Uuid::new_v4();
    let verified = project.desktop_rf_attempts()?;
    assert_eq!(verified.len(), 6);
    assert!(project.desktop_design_attempt(saved)?.is_none());
    assert!(project.desktop_past_design_attempt(other)?.is_none());
    let job = design(&mut project, saved, 90, "completed", true);
    assert_eq!(project.desktop_design_attempt(saved)?.unwrap().job, job);
    assert_eq!(project.desktop_past_design_attempt(other)?.unwrap().job, job);
    assert_eq!(project.desktop_rf_attempts()?, verified);
    project.state.rf_validations.clear();
    assert!(project.desktop_rf_attempts().is_err());
    assert!(project.desktop_design_attempt(saved).is_err());
    assert!(project.desktop_past_design_attempt(other).is_err());
    Ok(())
}

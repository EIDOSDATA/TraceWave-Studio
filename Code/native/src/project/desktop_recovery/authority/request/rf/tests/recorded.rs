//! @brief 실제 openEMS의 과거 완료본과 취소본을 각각 복사해 응답과 이후 판정을 대조한다.

use super::*;
use crate::project::recorded_fixture::open_copy;
use std::{env, path::PathBuf};

/// @brief 검수용 입력을 보관한 경로에서 공개 요청의 원래 키와 응답을 가져온다.
fn request(source: &str, file: &str) -> Result<Value>
{
    let path = PathBuf::from(env::var_os(source).unwrap()).join(file);
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

/// @brief 실행기 재등록이나 재계산 없이 접수 당시의 키로 보존 기록만 조회한다.
fn lookup(project: &Project, params: &Value) -> Result<Value>
{
    let epoch = serde_json::from_value(params["request_key_epoch"].clone())?;
    let key = params["request_key"].as_str().unwrap();
    let value = project.desktop_request_source().lookup_request_key(epoch, key)?;
    assert!(!value.to_string().contains(key));
    Ok(value["receipt"].clone())
}

/// @brief 실제 실행 중 받은 취소 요청 응답과 종료 확인 뒤 캠페인 및 실행의 상태를 각각 표시한다.
#[test]
#[ignore = "TRACEWAVE_D61_RF_CANCEL에 네이티브 실행 중 취소한 독립 프로젝트와 공개 응답이 필요합니다."]
fn native_cancellation_acknowledgment_is_distinct_from_shutdown() -> Result<()>
{
    let base = "TRACEWAVE_D61_RF_CANCEL";
    let directory = tempfile::tempdir()?;
    let project = open_copy(base, directory.path(), "독립 RF 캠페인",
        "815287d8ba8a9bb65c3a56f5529ad01780d05d3a8291bf54b2839099a5c63c75");
    let reader = project.desktop_request_source();
    let file = reader.path().join(STATE_FILE);
    let before = fs::read(&file)?;
    let cancellation = request(base, "cancel.json")?;
    let receipt = lookup(&project, &cancellation["params"])?;
    assert_eq!(receipt["response"], cancellation["result"]);
    assert_eq!(receipt["response"]["status"], "cancel_requested");
    assert_eq!(receipt["state"], "cancelled");
    assert_eq!(receipt["controls"], 4);
    let jobs = receipt["jobs"].as_array().unwrap();
    assert_eq!(jobs.len(), 7);
    let solve = request(base, "dipole-1.solve.json")?;
    let job = lookup(&project, &solve["params"])?;
    assert_eq!(job["kind"], "job");
    assert_eq!(job["id"], solve["result"]["job_id"]);
    assert_eq!(job["state"], "cancelled");
    assert_eq!(jobs.iter().filter(|row| row["state"] == "completed").count(), 6);
    assert!(jobs.iter().any(|row| row["job_id"] == job["id"] && row["state"] == job["state"]));
    for (index, name) in ["before.json", "after.json"].iter().enumerate()
    {
        let request = request(base, name)?;
        let history = lookup(&project, &request["params"])?;
        assert_eq!(history["response"], request["result"]);
        assert_eq!(receipt["reports"][index]["report_id"], request["result"]["report_id"]);
        assert_eq!(receipt["reports"][index]["independent_reference"], "not_established");
        assert_eq!(receipt["reports"][index]["measurement"], "unknown");
    }
    assert_eq!(fs::read(file)?, before);
    Ok(())
}

/// @brief 과거 세 격자 실행의 초도 비교와 수렴 미확립 및 실측 미기록을 구별한다.
#[test]
#[ignore = "TRACEWAVE_D61_RF_FULL에 기존 세 격자 완료본과 midpoint.json이 필요합니다."]
fn completed_grid_stages_do_not_imply_measurement_or_convergence() -> Result<()>
{
    let base = "TRACEWAVE_D61_RF_FULL";
    let directory = tempfile::tempdir()?;
    let project = open_copy(base, directory.path(), "독립 RF 캠페인",
        "8074ea1f3df476ad93d584305e73b77ff9aca1ddb44ab2354d1b69cea923f40a");
    let file = project.desktop_request_source().path().join(STATE_FILE);
    let before = fs::read(&file)?;
    let midpoint = request(base, "midpoint.json")?;
    let receipt = lookup(&project, &midpoint["campaign"]["request"])?;
    assert_eq!(receipt["response"], midpoint["campaign"]["result"]);
    assert_eq!(receipt["state"], "recorded");
    assert_eq!(receipt["controls"], 3);
    let jobs = receipt["jobs"].as_array().unwrap();
    assert_eq!(jobs.len(), 12);
    assert!(jobs.iter().all(|job| job["state"] == "completed"));
    let job = lookup(&project, &midpoint["solveRequest"])?;
    assert_eq!(job["kind"], "job");
    assert_eq!(job["id"], midpoint["solveAck"]["job_id"]);
    assert_eq!(job["state"], "completed");
    let reports = receipt["reports"].as_array().unwrap();
    assert_eq!(reports.len(), 2);
    assert_eq!(reports[0]["assessment_hash"], midpoint["first"]["assessment_hash"]);
    assert_eq!(reports[0]["independent_reference"], "not_established");
    assert_eq!(reports[1]["independent_reference"], "within_preliminary_reference");
    assert_eq!(reports[1]["mesh"], "observed_not_established");
    assert_eq!(reports[1]["measurement"], "unknown");
    assert_eq!(reports[1]["status"], "partial_evidence");
    assert_eq!(fs::read(file)?, before);
    Ok(())
}

/// @brief 판정 원문과 영수증이 모두 정상이더라도 실행이 적은 과거 보고서를 최신으로 바꿀 수 없다.
#[test]
#[ignore = "TRACEWAVE_D61_RF_FULL에 서로 다른 실행 시점의 판정 두 건이 필요합니다."]
fn a_reordered_report_cannot_hide_later_jobs() -> Result<()>
{
    let directory = tempfile::tempdir()?;
    let project = open_copy("TRACEWAVE_D61_RF_FULL", directory.path(), "독립 RF 캠페인",
        "8074ea1f3df476ad93d584305e73b77ff9aca1ddb44ab2354d1b69cea923f40a");
    let reader = project.desktop_request_source();
    drop(project);
    let file = reader.path().join(STATE_FILE);
    let original = fs::read(&file)?;
    let mut state: Value = serde_json::from_slice(&original)?;
    let campaign = state["rf_validations"].as_object_mut().unwrap().values_mut().next().unwrap();
    let id = serde_json::from_value(campaign["id"].clone())?;
    campaign["reports"].as_array_mut().unwrap().reverse();
    fs::write(&file, serde_json::to_vec(&state)?)?;
    assert!(matches!(reader.lookup_request_id(id), Err(Error::Integrity(_))));
    fs::write(&file, original)?;
    assert_eq!(reader.lookup_request_id(id)?["receipt"]["state"], "recorded");
    Ok(())
}

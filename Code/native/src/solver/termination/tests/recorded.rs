//! @brief 436에 남은 두 완료 실행과 한 번의 미도달 기록을 원본에 쓰지 않고 대조한다.

use super::*;
use crate::canonical::sha256;
use std::path::PathBuf;

const ENVIRONMENT: &str = "TRACEWAVE_D20_OUTPUT";

/// @brief 승인 당시의 상태와 일치하는 파일에서 해당 작업의 기록을 선택한다.
fn job(root: &Path, hash: &str, id: &str) -> Result<Value>
{
    let raw = fs::read(root.join("state.json"))?;
    assert_eq!(sha256(&raw), hash);
    let state: Value = serde_json::from_slice(&raw)?;
    let jobs = state["jobs"].as_object().unwrap();
    Ok(jobs.values().find(|entry| entry["id"] == id).unwrap().clone())
}

/// @brief 다른 종료 조건의 두 실행을 각각의 입력과 통계에 맞추고 당시 저장된 모든 결과 파일의 해시를 확인한다.
#[test]
#[ignore = "TRACEWAVE_D20_OUTPUT에 436의 종료 근거 승인 사본이 필요합니다."]
fn approved_runs_retain_original_settings_and_recordings() -> Result<()>
{
    let root = PathBuf::from(std::env::var_os(ENVIRONMENT).unwrap()).join("기록 포함 완료/Rust");
    let state_hash = "c54a06dba80682729c3de3421a9cf5d49bcd1f07a95f05061a92fd151c858713";
    for (id, run, steps, limit, ratio) in [
        ("f6da59a0-0d30-45f9-a476-4033388ee56f", "25ebf92e-a091-4616-94ce-642b3bde1d3c", 3366, 12_000, 0.001),
        ("f991796d-8e79-493e-b37b-5096ee8b0213", "b6e59e39-030f-4eaa-981e-697346ca73a7", 3002, 20_000, 0.0001),
    ]
    {
        let entry = job(&root, state_hash, id)?;
        assert_eq!(entry["run_id"], run);
        let folder = root.join("runs").join(run);
        let entries = entry["artifacts"].as_array().unwrap();
        let manifest = entries.iter().find(|item| item["role"] == "raw_manifest").unwrap();
        let raw = fs::read(folder.join("manifest.json"))?;
        assert_eq!(manifest["sha256"], sha256(&raw));
        let record: Value = serde_json::from_slice(&raw)?;
        assert_eq!(record["provenance"]["run_id"], run);
        let artifacts = record["artifacts"].as_array().unwrap();
        assert_eq!(artifacts.len() + 1, entries.len());
        for file in artifacts
        {
            let relative = file["uri"].as_str().unwrap();
            let bytes = fs::read(folder.join(relative))?;
            assert_eq!(file["bytes"], bytes.len());
            assert_eq!(file["sha256"], sha256(&bytes));
        }
        let case: Value = serde_json::from_slice(&fs::read(folder.join("case.json"))?)?;
        assert_eq!(case["timesteps"], limit);
        assert_eq!(case["end_criterion"], ratio);
        let directory = folder.join("excitation-1");
        let log = fs::read_to_string(directory.join("native.log"))?;
        let recorded = &record["runs"][0]["statistics"];
        let pid = u32::try_from(recorded["process_id"].as_u64().unwrap()).unwrap();
        let seconds = recorded["elapsed_seconds"].as_f64().unwrap();
        let verified = pcb_column(&directory, &log, limit, ratio, 1, pid, seconds)?;
        assert_eq!(verified["timesteps"], steps);
        assert_eq!(&verified, recorded);
        if steps == 3002
        {
            assert_eq!(entries.len(), 28);
            assert_eq!(case["field_probe"]["frequency_hz"], 3.0e9);
            let frequencies: [f64; 2] = serde_json::from_value(case["radiation"]["request"]["frequency_hz"].clone())?;
            assert_eq!(frequencies, [2.8e9, 3.4e9]);
            assert_eq!(record["runs"][0]["radiation_transform"]["state"], "completed");
            assert!(artifacts.iter().any(|file| file["uri"] == "excitation-1/pcb_probe_E.h5"));
            assert!(artifacts.iter().any(|file| file["uri"] == "excitation-1/pcb_nf2ff.h5"));
        }
    }
    assert_eq!(sha256(&fs::read(root.join("state.json"))?), state_hash);
    Ok(())
}

/// @brief 미도달 시 결과 파일을 발행하지 않았으며 현재 판정의 진단 형식이 과거 기록과 같음을 검증한다.
#[test]
#[ignore = "TRACEWAVE_D20_OUTPUT에 436의 잔류 미도달 승인 사본이 필요합니다."]
fn approved_unmet_threshold_has_no_published_result() -> Result<()>
{
    let root = PathBuf::from(std::env::var_os(ENVIRONMENT).unwrap()).join("잔류 미도달/Rust");
    let entry = job(&root, "08f37c1617f256982c51f663113f393851ed5b75defd05c0b4662cb1ecc9fd1a",
        "54d581fe-36ea-4b30-aed7-0a91a5917569")?;
    let event = entry["events"].as_array().unwrap().last().unwrap();
    assert_eq!(event["state"], "failed");
    assert_eq!(event["error"]["code"], "E_SOLVER");
    assert!(entry["artifacts"].as_array().is_none_or(Vec::is_empty));
    assert!(!root.join("runs").join(entry["run_id"].as_str().unwrap()).exists());
    let termination = &event["error"]["details"]["native_termination"];
    assert_eq!(termination["state"], "energy_threshold_unmet");
    assert_eq!(termination["timesteps"], 1000);
    assert_eq!(termination["max_timesteps"], 1000);
    assert_eq!(termination["target_energy_ratio"], 0.0001);
    assert_eq!(termination["process_id"], 7004);
    assert_eq!(termination["elapsed_seconds"], 11.6377268);
    Ok(())
}

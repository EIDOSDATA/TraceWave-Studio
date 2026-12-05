//! @brief 고정 PEC의 네이티브 해석과 해시로 봉인한 원시 자료 재후처리를 실행한다.

use std::{fs, path::Path, time::Duration};

use serde_json::{Value, json};

use super::{END_CRITERION, FREQUENCY_HZ, MAX_TIMESTEPS, PROFILE, RECORDING, plan, result};
use crate::canonical::sha256;
use crate::solver::{RAW_LIMIT, RUN_SCHEMA, RunControl, SolverInputs, SolverMode, StagedSolve, artifact,
    radiation, read_run_file, run_native_child, solver_digest};
use crate::{Error, Result, canonical_bytes};

const RAW_DIRECTORY: &str = "raw";
const XML: &str = "reference.xml";
const LOG: &str = "native.log";
const NF_XML: &str = "nf2ff.xml";
const NF_LOG: &str = "nf2ff.log";
const FAR_FIELD: &str = "reference_nf2ff.h5";
const WAVEFORMS: [&str; 2] = ["port_ut_1", "port_it_1"];
const STATISTICS: &str = "openEMS_stats.txt";

/// @brief 저장한 준비 XML로 새 계산을 하거나 동일한 봉인 자료를 읽어 후처리한다.
pub(in crate::solver) fn execute(root: &Path, command: &SolverInputs, mode: &SolverMode, engine_hash: &str,
    control: &RunControl<'_>) -> Result<StagedSolve>
{
    control.check()?;
    let plan_value = &command.plan;
    let dipole = plan::validated_fixture(plan_value)?;
    let [source] = command.xml.as_slice() else
    {
        return Err(Error::Integrity("고정 PEC 해석은 봉인된 한 개의 입력이 필요합니다."));
    };
    if source.as_slice() != dipole.openems_xml().as_bytes()
    {
        return Err(Error::Integrity("고정 PEC의 실행 XML이 검토한 조건과 다릅니다."));
    }
    let stage = tempfile::Builder::new().prefix("openems-reference-").tempdir_in(root)?;
    let output = stage.path().join("output");
    let raw = output.join(RAW_DIRECTORY);
    fs::create_dir_all(&raw)?;
    let nf_xml = radiation::transform_xml(RECORDING, &[FREQUENCY_HZ], &dipole.theta_deg, &dipole.phi_deg, [0.0; 3]);
    let names = raw_file_names();
    let process = match mode
    {
        SolverMode::OpenEms(engine) => execute_native(engine, engine_hash, &raw, source, &nf_xml, plan_value, control)?,
        SolverMode::Raw {id, directory, manifest} =>
        {
            if manifest["provenance"]["analysis_profile"] != PROFILE
            {
                return Err(Error::Integrity("고정 PEC 재후처리에는 같은 프로파일의 원시 결과가 필요합니다."));
            }
            restore_raw(directory, manifest, &raw, &names, control)?;
            json!({"fdtd_executed": false, "nf2ff_executed": false, "source_run_id": id})
        }
    };
    if read_run_file(&raw, XML, RAW_LIMIT)? != *source || read_run_file(&raw, NF_XML, RAW_LIMIT)? != nf_xml.as_bytes()
    {
        return Err(Error::Integrity("고정 PEC 원시 자료의 XML이 봉인된 해석 및 NF2FF 입력과 다릅니다."));
    }
    let (statistics, termination) = statistics_and_termination(&raw, dipole.lines_mm.len().pow(3))?;
    if let SolverMode::Raw {manifest, ..} = mode
        && (manifest["runs"][0]["statistics"] != statistics || manifest["runs"][0]["termination"] != termination)
    {
        return Err(Error::Integrity("고정 PEC 원시 결과의 종료 근거가 게시한 기록과 다릅니다."));
    }
    let mut artifacts = names.iter().map(|name| artifact(&output, &format!("{RAW_DIRECTORY}/{name}")))
        .collect::<Result<Vec<_>>>()?;
    let (execution_mode, raw_result_id) = match mode
    {
        SolverMode::OpenEms(_) => ("solve_and_postprocess", None),
        SolverMode::Raw {id, ..} => ("postprocess_only", Some(*id)),
    };
    let snapshot = &plan_value["snapshot"];
    let case_bytes = canonical_bytes(&plan_value["case"])?;
    fs::write(output.join("case.json"), &case_bytes)?;
    let provenance = json!({
        "project_id": snapshot["project_id"], "revision_id": snapshot["revision_id"], "source_hash": snapshot["content_hash"],
        "run_id": command.run, "analysis_profile": PROFILE, "analysis_plan_id": plan_value["plan_id"],
        "prepared_plan_id": command.prepared_ref["prepared_plan_id"], "prepared_plan_hash": command.prepared_ref["content_hash"],
        "execution_mode": execution_mode, "raw_result_id": raw_result_id, "input_scope": "explicit_synthetic_reference",
        "engine_sha256": engine_hash, "nf2ff_sha256": plan_value["runtime_identity"]["nf2ff_sha256"],
        "openems_version": "0.37.0", "csxcad_version": "0.7.0", "case_sha256": sha256(&case_bytes)
    });
    let evidence = json!({
        "excited_port": 1, "xml_sha256": sha256(source), "statistics": statistics,
        "termination": termination, "process": process
    });
    let raw_manifest = json!({"execution": evidence, "files": artifacts});
    control.check()?;
    let waveforms = WAVEFORMS.map(|file| read_run_file(&raw, file, RAW_LIMIT));
    let [voltage, current] = waveforms;
    let waves = [voltage?, current?];
    let far_field = read_run_file(&raw, FAR_FIELD, RAW_LIMIT)?;
    result::write(&output, plan_value, &provenance, &raw_manifest, [&waves[0], &waves[1]], far_field)?;
    for name in ["case.json", "network.json", "network.s1p", "normalized.json", "radiation.json", "independent-reference.json"]
    {
        artifacts.push(artifact(&output, name)?);
    }
    let manifest = json!({
        "schema": RUN_SCHEMA, "state": "completed", "provenance": provenance, "case_name": super::CASE,
        "completed_at": time::OffsetDateTime::now_utc().unix_timestamp_nanos().to_string(),
        "runs": [evidence], "artifacts": artifacts, "radiation_recording": plan_value["case"]["radiation_recording"],
        "physics_validated": false, "measurement_validated": false
    });
    fs::write(output.join("manifest.json"), canonical_bytes(&manifest)?)?;
    let staged = StagedSolve {stage, run: command.run};
    staged.check_output(plan::OUTPUT_BYTES)?;
    control.check()?;
    Ok(staged)
}

/// @brief 물리 해석과 원거리장 변환을 각각 감시하고 양쪽 실행기 해시를 전후에 확인한다.
fn execute_native(engine: &Path, engine_hash: &str, raw: &Path, source: &[u8], transform: &str, plan: &Value,
    control: &RunControl<'_>) -> Result<Value>
{
    let nf = radiation::executable(engine)?;
    let pinned = &plan["runtime_identity"]["nf2ff_sha256"];
    if pinned != &json!(solver_digest(&nf)?)
    {
        return Err(Error::Version("준비에서 고정한 NF2FF 실행 파일과 다릅니다."));
    }
    fs::write(raw.join(XML), source)?;
    let options = [XML, "--engine=multithreaded", "--numThreads=2", "--dump-statistics", "--exact-endcriteria"];
    let (solve_pid, solve_seconds) = run_native_child(engine, raw, &options, LOG,
        "고정 PEC 참조의 openEMS 해석이 실패했습니다.", Duration::from_secs(plan::MAX_SECONDS), control)?;
    let native_points = plan["resource_estimate"]["estimated_grid_points"].as_u64().unwrap_or_default() as usize;
    statistics_and_termination(raw, native_points)?;
    for name in surface_file_names()
    {
        artifact(raw, &name)?;
    }
    fs::write(raw.join(NF_XML), transform.as_bytes())?;
    let (nf_pid, nf_seconds) = run_native_child(&nf, raw, &[NF_XML], NF_LOG,
        "고정 PEC 참조의 NF2FF 변환이 실패했습니다.", Duration::from_secs(120), control)?;
    if solver_digest(engine)? != engine_hash || pinned != &json!(solver_digest(&nf)?)
    {
        return Err(Error::Integrity("고정 PEC 실행 중 openEMS 또는 NF2FF 파일이 바뀌었습니다."));
    }
    Ok(json!({"fdtd_executed": true, "nf2ff_executed": true,
        "solve_pid": solve_pid, "solve_seconds": solve_seconds, "nf2ff_pid": nf_pid, "nf2ff_seconds": nf_seconds}))
}

/// @brief 검토 계획의 여섯 면 E/H 파일 이름을 열거한다.
fn surface_file_names() -> impl Iterator<Item = String>
{
    ["E", "H"].into_iter().flat_map(|field| (0..6).map(move |face| format!("{RECORDING}_{field}_{face}.h5")))
}

/// @brief 재후처리에 필요한 봉인 자료 이름을 고정한다.
fn raw_file_names() -> Vec<String>
{
    [XML, LOG, NF_XML, NF_LOG, FAR_FIELD, STATISTICS, "openEMS_run_stats.txt"]
        .into_iter().chain(WAVEFORMS).map(str::to_owned).chain(surface_file_names()).collect()
}

/// @brief 원 실행을 그대로 보존하고 검사한 원시 파일만 격리된 재후처리 폴더로 사본화한다.
fn restore_raw(original: &Path, manifest: &Value, raw: &Path, names: &[String], control: &RunControl<'_>) -> Result<()>
{
    let records = manifest["artifacts"].as_array().ok_or(Error::Integrity("고정 PEC의 봉인 산출물 목록이 필요합니다."))?;
    for name in names
    {
        control.check()?;
        let relative = format!("{RAW_DIRECTORY}/{name}");
        let row = records.iter().find(|row| row["uri"] == relative)
            .ok_or(Error::MissingArtifact("고정 PEC 재후처리에 필요한 원시 산출물이 없습니다."))?;
        let data = read_run_file(original, &relative, RAW_LIMIT)?;
        if row["bytes"] != data.len() || row["sha256"] != sha256(&data)
        {
            return Err(Error::Integrity("고정 PEC 재후처리 원시 자료의 크기 또는 해시가 다릅니다."));
        }
        fs::write(raw.join(name), data)?;
    }
    Ok(())
}

/// @brief 실제 통계와 에너지 종료 줄을 함께 확인하고 시간 단계 상한을 실패로 처리한다.
fn statistics_and_termination(raw: &Path, points: usize) -> Result<(Value, Value)>
{
    let failure = Error::Solver("고정 PEC의 실제 격자, 반복 수 또는 에너지 종료 근거가 다릅니다.");
    let text = String::from_utf8(read_run_file(raw, STATISTICS, RAW_LIMIT)?)
        .map_err(|_| Error::Solver("고정 PEC 통계 인코딩이 다릅니다."))?;
    let values: Vec<_> = text.lines().filter_map(|line| line.split_whitespace().next())
        .map(str::parse::<f64>).collect::<std::result::Result<_, _>>()
        .map_err(|_| Error::Solver("고정 PEC native 통계는 유한 수여야 합니다."))?;
    if values.len() < 6 || !values.iter().all(|value| value.is_finite()) || values[0] != points as f64
        || values[1] <= 0.0 || values[2].fract() != 0.0 || values[2] <= 0.0 || values[2] >= f64::from(MAX_TIMESTEPS)
    {
        return Err(failure);
    }
    let steps = values[2] as u32;
    let log = String::from_utf8(read_run_file(raw, LOG, RAW_LIMIT)?)
        .map_err(|_| Error::Solver("고정 PEC 종료 로그 인코딩이 다릅니다."))?;
    if !log.contains("version v0.37.0") || !log.contains("CSXCAD -- Version: v0.7.0")
    {
        return Err(Error::Version("고정 PEC 검증에 openEMS 0.37.0과 CSXCAD 0.7.0이 필요합니다."));
    }
    let lower = log.to_ascii_lowercase();
    if ["checkabortcond", "aborting simulation", "max. number of timesteps was reached", "fallback to pec"]
        .into_iter().any(|token| lower.contains(token))
        || !log.contains("Exact-endcriteria: evaluating the end criteria every ")
    {
        return Err(failure);
    }
    let prefix = "RunFDTD: end-criteria of -";
    let mut stops = log.lines().filter_map(|line| line.trim().strip_prefix(prefix));
    let evidence = stops.next().and_then(termination_fields);
    let Some([goal, iterations, decay]) = evidence.filter(|_| stops.next().is_none()) else
    {
        return Err(failure);
    };
    let target_db = -10.0 * END_CRITERION.log10();
    let goal_db = goal.parse::<f64>().unwrap_or(f64::NAN);
    let decay_db = decay.parse::<f64>().unwrap_or(f64::NAN);
    if !goal_db.is_finite() || (goal_db - target_db).abs() > 0.011
        || decay_db.is_nan() || decay_db + 0.011 < target_db || iterations.parse::<u32>().ok() != Some(steps)
    {
        return Err(failure);
    }
    let statistics = json!({"native_cells": points, "timestep_seconds": values[1], "iterations": steps, "raw_values": values});
    let termination = json!({"status": "end_criterion_reached", "iterations": steps, "target_energy_ratio": END_CRITERION,
        "reported_decay_db": decay_db.is_finite().then_some(decay_db), "reported_zero_energy": decay_db.is_infinite(),
        "evidence": [goal, iterations, decay], "exact_endcriterion_schedule": true});
    Ok((statistics, termination))
}

/// @brief 로그에 기록된 목표 dB, 종료 반복, 감쇠 dB의 원문을 유지한다.
fn termination_fields(line: &str) -> Option<[&str; 3]>
{
    let (goal, rest) = line.split_once("dB reached after ")?;
    let (iterations, decay) = rest.split_once(" timesteps (-")?;
    Some([goal, iterations, decay.strip_suffix("dB)")?])
}

//! @brief 436의 정합망 결과 사본에서 당시 부하·회로·전력 진단을 읽고 원문 변경을 검출한다.

use super::*;
use crate::project::recorded_fixture::open_copy;
use crate::project::PinnedResultQuery;
use std::fs;
use std::path::Path;
use uuid::Uuid;

const S_RESULT: &str = "9ad0635d-7ad2-5fc7-a53c-924c064ba89d";
const S_EARLIER: &str = "d7847365-569d-5bb3-b05d-fe9deb2f62a2";
const Z_RESULT: &str = "8d638c33-0d15-5298-9731-cc94ab0430c6";
const LONG: &str = "928258b0-d2e8-5c6d-8664-a8472112ce79";
const S_LOAD: &str = "a39fe0375cd54bf4485628665ffbd7927363b09820716397f9e02c03f80f9ed9";
const Z_LOAD: &str = "9d0a24b18c614b744c57f2c22be7f60619b8bdf1fd76a5d447b0d5b3cd6ccd2c";

/// @brief 검증 사본의 저장 개정을 확인하고 단일 기록자는 복사한 프로젝트에만 연다.
fn recording(base: &Path) -> Project
{
    let project = open_copy("TRACEWAVE_S11_MATCHING_RESULTS", base, "Rust",
        "10f23c371077cf1de8813ec0732da21757ccf8eb62293ce8d41eeb782880393b");
    assert_eq!(project.saved_revision().to_string(), "423672ee-2181-4afd-b3ec-d166d786a856");
    project
}

/// @brief 일반 결과와 고정 조회가 같은 개정의 자료를 가리키도록 원래 선택을 구성한다.
fn selected(project: &Project, dataset: &str) -> Value
{
    json!({"kind":"network", "dataset_id":dataset, "revision_id":project.saved_revision(), "snapshot_id":null})
}

/// @brief 반올림된 기록과 대조하되 전력은 백분율로 변환하기 전의 비율을 사용한다.
fn near(value: &Value, expected: f64)
{
    assert!((value.as_f64().unwrap() - expected).abs() < 1e-10);
}

/// @brief S와 Z 원래 기준면, 특이값과 조건 불량, 단위 전력과 마지막 1001번째 표본을 대조한다.
#[test]
#[ignore = "TRACEWAVE_S11_MATCHING_RESULTS에 436의 시안78 정합 결과 사본이 필요합니다."]
fn recorded_matching_results_use_their_original_load_and_power() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let project = recording(folder.path());
    let state = fs::read(project.root.join("state.json"))?;
    for (dataset, kind, hash, offset) in [
        (S_RESULT, "S", S_LOAD, 0), (S_EARLIER, "S", S_LOAD, 0), (Z_RESULT, "Z", Z_LOAD, 0),
        (LONG, "S", "9d06128d4c15c0aba95ca14da8e12ecdc4e83179e51e6e3c0aea5b7fe259c176", 8),
        (LONG, "S", "9d06128d4c15c0aba95ca14da8e12ecdc4e83179e51e6e3c0aea5b7fe259c176", 1000),
    ]
    {
        let source = selected(&project, dataset);
        let description = project.describe_result(&source)?;
        let pin = &description["pin"];
        let conditions = project.desktop_matching_conditions(&source, pin)?;
        assert_eq!(conditions["source_hash"], hash);
        assert_eq!(conditions["source_kind"], kind);
        assert_eq!(conditions["load_reference_plane"], "시험 기준면");
        assert_eq!(conditions["power_basis"], "unit_incident_power_at_each_input");
        assert_eq!(conditions["loss_model"], "ideal_rlc_only");
        let entry = project.pinned_network_record(&source, pin)?;
        let query = json!({"offset":offset, "limit":8});
        let public = project.read_network_diagnostics(project.head(), Uuid::parse_str(dataset).unwrap(), &query)?;
        let pinned = project.read_pinned_network_diagnostics(&source, pin, &entry["dataset"], &query)?;
        assert_eq!(pinned, public);
        let rows = pinned["diagnostics"].as_array().unwrap();
        let page = project.read_pinned_result(&source, pin, PinnedResultQuery::Page { channel:[0, 0], offset, limit:8 })?;
        let samples = page["page"]["samples"].as_array().unwrap();
        assert_eq!(rows.len(), samples.len());
        for (row, sample) in rows.iter().zip(samples)
        {
            assert_eq!(row["frequency_hz"], sample["frequency_hz"]);
            assert_eq!(row["status"], sample["status"]);
        }
        if dataset == LONG
        {
            assert_eq!(conditions["input_reference_plane"], "회로 입력면");
            assert_eq!(pinned["total"], 1001);
            assert_eq!(samples[0]["index"], offset);
            near(&samples[0]["frequency_hz"], 1e9 + offset as f64 * 1e6);
            if offset == 1000
            {
                assert_eq!(samples.len(), 1);
                assert!(pinned["next_offset"].is_null());
            }
            continue;
        }
        assert_eq!(conditions["input_reference_plane"], "Windows 회로 입력면");
        assert_eq!(rows[2]["status"], "missing");
        assert!(samples[2]["real"].is_null());
        assert!(rows[2]["power_budget"].is_null());
        if dataset == Z_RESULT
        {
            near(&samples[0]["z0_ohm"][0][0], 50.0);
            assert_eq!(rows[3]["load_conversion"]["status"], "singular");
            assert_eq!(rows[4]["load_conversion"]["status"], "ill_conditioned");
            assert!(rows[3]["power_budget"].is_null());
            continue;
        }
        if dataset == S_RESULT
        {
            assert_eq!(pin["dataset_sha256"], "4c6eebe44612b12a00f7a6c1c63d8bdcc4d2c5feaa949091c666b238ed579256");
        }
        near(&samples[0]["z0_ohm"][0][0], 25.0);
        near(&samples[1]["real"], 0.4967157644);
        near(&samples[1]["imag"], 0.0440924465);
        let budget = &rows[1]["power_budget"];
        near(&budget["after_load_fraction"], 0.36847055708809134);
        near(&budget["after_reflected_fraction"], 0.24867069443515072);
        near(&budget["ideal_circuit_loss_fraction"], 0.382858748476758);
        assert_eq!(samples[3]["valid"], true);
        assert_eq!(rows[3]["power_budget"]["status"], "active_or_unresolved");
    }
    assert_eq!(state, fs::read(project.root.join("state.json"))?);
    Ok(())
}

/// @brief 부하 사본 손상·입력 바꿔치기·기준면 변경을 각각 거절하며 독립 결과 표본은 보존한다.
#[test]
#[ignore = "TRACEWAVE_S11_MATCHING_RESULTS에 436의 시안78 정합 결과 사본이 필요합니다."]
fn changed_load_plane_or_definition_cannot_be_shown_as_the_pinned_result() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let project = recording(folder.path());
    let state = fs::read(project.root.join("state.json"))?;
    let source = selected(&project, S_RESULT);
    let description = project.describe_result(&source)?;
    let pin = &description["pin"];
    let mut result = project.pinned_source(&source, pin)?;
    let entry = &result.record["entry"];
    let load = registered(&result.document["extensions"][crate::project::NETWORK_LIBRARY]["datasets"], &entry["inputs"][0])?;
    let path = project.root.join(load["dataset"]["uri"].as_str().unwrap());
    let bytes = fs::read(&path)?;
    let mut changed = bytes.clone();
    changed[0] ^= 1;
    fs::write(&path, changed)?;
    assert!(matches!(project.desktop_matching_conditions(&source, pin), Err(Error::Integrity(_))));
    let page = project.read_pinned_network_diagnostics(&source, pin, &entry["dataset"], &json!({"offset":0, "limit":8}));
    assert!(matches!(page, Err(Error::Integrity(_))));
    assert_eq!(project.describe_result(&source)?, description);
    fs::write(path, bytes)?;
    conditions(&project, &result)?;
    for field in ["source_hash", "source_kind", "input_reference_plane", "load_reference_plane"]
    {
        let original = result.dataset["provenance"]["matching_conditions"][field].take();
        result.dataset["provenance"]["matching_conditions"][field] = json!("불일치");
        assert!(matches!(conditions(&project, &result), Err(Error::Integrity(_))), "{field}");
        result.dataset["provenance"]["matching_conditions"][field] = original;
    }
    result.record["entry"]["inputs"] = json!(["87548821-3ef8-5ed3-967e-4740f40a5cc2"]);
    assert!(matches!(conditions(&project, &result), Err(Error::Integrity(_))));
    let mut other = project.pinned_source(&source, pin)?;
    other.record["entry"]["circuit_id"] = json!("e19b7d4f-7002-5661-b6e0-0e736f8eb65c");
    assert!(matches!(conditions(&project, &other), Err(Error::Integrity(_))));
    assert_eq!(state, fs::read(project.root.join("state.json"))?);
    Ok(())
}

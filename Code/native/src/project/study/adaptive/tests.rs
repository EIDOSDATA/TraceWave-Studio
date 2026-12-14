//! @brief 전계 적응 연구의 반복 및 메모리 입력과 기존 전계의 봉인 조건을 검증한다.

use super::{Limits, Project, Uuid, json};
use std::fs;
use crate::project::recorded_fixture::copy_project;
use std::path::PathBuf;

/// @brief 한도 경계는 허용하고 초과값, 빈 회차와 정수가 아닌 규칙 수를 거절한다.
#[test]
fn adaptive_budget_bounds_are_inclusive()
{
    let input = json!({
        "threshold_fraction":0.005,"max_rules":2,"memory_limit_mib":147,
        "max_rounds":1,"max_s11_complex_delta":2.0
    });
    for (field, low, high) in [("max_rounds",1,5), ("max_rules",1,16), ("memory_limit_mib",128,16384)]
    {
        for value in [low - 1, low, high, high + 1]
        {
            let mut limits = input.clone();
            limits[field] = json!(value);
            assert_eq!(Limits::read(&limits).is_ok(), (low..=high).contains(&value), "{field}={value}");
        }
    }
    let mut invalid = input;
    invalid["max_rules"] = json!(1.5);
    assert!(Limits::read(&invalid).is_err());
}

/// @brief 실제 전계에서 새 후보를 만든 연구와 147 MiB 및 한 점 선택의 종료 사유를 분리한다.
#[test]
#[ignore = "438의 3 GHz 적응 전계 연구 세 건을 포함한 독립 보존 사본이 필요합니다."]
fn recorded_adaptive_study_retains_three_setup_outcomes()
{
    let base = PathBuf::from(std::env::var_os("TRACEWAVE_D21_ADAPTIVE").unwrap());
    let digest = crate::canonical::sha256(&fs::read(base.join("state.json")).unwrap());
    assert_eq!(digest, "9d9c20feb31ae113df5f34cd52bfbe931c70e3403c4bdc8b11ffe86126ce7192");
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("Rust 실제 실행");
    copy_project(&base, &path);
    let mut project = Project::open(&path).unwrap();
    let state = fs::read(path.join("state.json")).unwrap();
    let jobs = project.desktop_job_list();
    let source = "f7e2c4ac-fae1-4124-84a3-1231c04959e1";
    for (id, reason, memory, count) in [
        ("6ef06811-c040-4a11-9691-99829c34309b", "no_eligible_change", 1024, 1),
        ("bc059628-4310-42a6-9270-e8e082f0d714", "memory_limit", 147, 1),
        ("7caa5776-6e5b-491a-bf2b-87ae3d76ad76", "stability_reached", 1024, 2),
    ]
    {
        let id = Uuid::parse_str(id).unwrap();
        let view = project.saved_study_report(id).unwrap();
        let evidence = project.desktop_adaptive_evidence(id).unwrap();
        let peak = project.desktop_study_peak(id, &view["assessment_artifact"], 0);
        if count == 2
        {
            let peak = peak.unwrap();
            assert_eq!(peak["frequency_hz"].as_f64(), Some(3.75e9));
            assert_eq!(peak["samples"][0]["run"], source);
            for sample in peak["samples"].as_array().unwrap()
            {
                assert_eq!(sample["index"], 7);
            }
            assert!((peak["delta"].as_f64().unwrap() - 0.08048728990969849).abs() < 1e-15);
        }
        else
        {
            assert!(peak.is_err());
        }
        let proposal = &evidence["decisions"][0];
        assert_eq!(evidence["assessment"], view["assessment_artifact"]);
        assert_eq!(proposal["run"], source);
        assert_eq!(proposal["source_points"], 121104);
        assert_eq!(proposal["field"], view["specification"]["field_adaptive"]["seed_field"]);
        if reason == "no_eligible_change"
        {
            assert_eq!(proposal["eligible"], 0);
            assert!(proposal["predicted_bytes"].is_null());
            let other = Uuid::parse_str("7caa5776-6e5b-491a-bf2b-87ae3d76ad76").unwrap();
            let decision = project.state.studies[&other].cases[0].field_decision.clone();
            let original = project.state.studies[&id].cases[0].field_decision.clone();
            project.state.studies.get_mut(&id).unwrap().cases[0].field_decision = decision;
            assert!(matches!(project.desktop_adaptive_evidence(id), Err(crate::Error::Integrity(_))));
            project.state.studies.get_mut(&id).unwrap().cases[0].field_decision = original;
        }
        else
        {
            assert_eq!(proposal["eligible"], 13);
            assert_eq!(proposal["next_points"], 128673);
            assert_eq!(proposal["predicted_bytes"], 154805408);
        }
        let progress = project.desktop_study_progress(id).unwrap();
        assert_eq!(progress["state"], "completed");
        assert_eq!(progress["source_revision_matches_current"], false);
        assert_eq!(progress["source_revision"], view["snapshot"]["revision_id"]);
        assert_eq!(progress["cases"][0]["attempt_count"], 0);
        assert_eq!(progress["cases"][0]["result_id"], source);
        let settings = &view["specification"]["field_adaptive"];
        assert_eq!(settings["seed"]["artifact_id"], source);
        assert_eq!(settings["physical_region"]["frequency_hz"].as_f64(), Some(3e9));
        assert_eq!(settings["limits"]["memory_limit_mib"], memory);
        assert_eq!(settings["limits"]["max_rounds"], 1);
        assert_eq!(view["snapshot"]["revision_id"], "c4befc78-add6-40c9-9688-11877d1d1699");
        assert_eq!(view["source_revision_matches_current"], false);
        assert_eq!(view["assessment"]["adaptive_mesh_decision"]["reason"], reason);
        assert_eq!(view["cases"].as_array().unwrap().len(), count);
        assert_eq!(view["cases"][0]["result_id"], source);
        if count == 2
        {
            let history = &progress["cases"][1]["attempts"];
            assert_eq!(history.as_array().unwrap().len(), 3);
            assert_eq!(history[0]["phase"], "prepare");
            assert_eq!(history[1]["state"], "cancelled");
            assert_eq!(history[2]["state"], "completed");
            assert_eq!(history[2]["run_id"], view["cases"][1]["result_id"]);
            let refinement = &view["cases"][1]["refinement"];
            assert_eq!(refinement["rules_added"], 2);
            assert_eq!(refinement["next_mesh_sha256"],
                "1ac06c4654ad3da3c38ff29c0f7adbd61a9ea41bf387c73908f94d750bca34e6");
            let samples = project.study_sample_comparison(id, 1).unwrap();
            assert_eq!(samples["rows"].as_array().unwrap().len(), 9);
            assert_eq!(samples["result_ids"], json!([source,"d30ee42a-fe3b-42f8-8a18-bfb5946a96ee"]));
        }
    }
    assert_eq!(project.desktop_job_list(), jobs);
    assert_eq!(fs::read(path.join("state.json")).unwrap(), state);
}

/// @brief 여러 회차가 실패해도 마지막 비교가 통과하면 반복 한도보다 먼저 판정한다.
#[test]
fn first_passing_pair_ends_refinement()
{
    use super::desktop::check_stop;
    let failed = json!({"passed":false});
    let passed = json!({"passed":true});
    let refined = json!({"status":"refined"});
    let proposals = [refined.clone(), refined.clone()];
    let mut saved = json!({"adaptive_mesh_decision":{"reason":"round_limit"},
        "port_stability":"not_established","radiation_mesh_stability":"not_evaluated"});
    let misses = [failed.clone(), failed.clone()];
    check_stop(&saved, &misses, &proposals, 2).unwrap();
    saved["port_stability"] = json!("passed");
    assert!(check_stop(&saved, &misses, &proposals, 2).is_err());
    saved["adaptive_mesh_decision"]["reason"] = json!("stability_reached");
    check_stop(&saved, &[failed.clone(), passed.clone()], &proposals, 2).unwrap();
    assert!(check_stop(&saved, &[passed.clone(), failed], &proposals, 2).is_err());
    assert!(check_stop(&saved, &[passed], &proposals, 2).is_err());
    saved["port_stability"] = json!("not_established");
    saved["adaptive_mesh_decision"]["reason"] = json!("unexpected_stop");
    assert!(check_stop(&saved, &[], &[json!({"status":"unexpected_stop"})], 2).is_err());
}

/// @brief 자원 상한으로 제안을 만들지 못하면 한도 변경과 사후 예측값 추가를 차단한다.
#[test]
fn resource_stop_has_only_the_sealed_limits()
{
    use super::desktop::check_resource_stop;
    let limits = json!({"max_rounds":2,"max_rules":3,"memory_limit_mib":147});
    let mut proof = json!({"status":"solver_resource_limit","limits":limits,"physical_selection":null});
    check_resource_stop(&proof, &limits).unwrap();
    assert!(check_resource_stop(&proof, &json!({"max_rounds":2})).is_err());
    proof["predicted_bytes"] = json!(0);
    assert!(check_resource_stop(&proof, &limits).is_err());
}

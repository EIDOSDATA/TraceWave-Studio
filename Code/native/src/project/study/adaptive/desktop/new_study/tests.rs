//! @brief 전계 연구 초안의 입력 한도와 원본 검증, 단일 접수와 재열기를 확인한다.

use super::{Error, Project, Uuid, Value, json, sha256};
use crate::project::recorded_fixture::copy_project;
use std::fs;
use std::path::PathBuf;

/// @brief 새 연구의 이름과 예산은 기존 전계 근거를 다시 계산하지 않고 검사한다.
#[test]
fn adaptive_draft_requires_a_name_and_complete_limits()
{
    let limits = json!({
        "threshold_fraction": 0.005, "max_rules": 2, "memory_limit_mib": 1024,
        "max_rounds": 1, "max_s11_complex_delta": 2.0
    });
    assert!(Project::check_desktop_adaptive_limits(&"가".repeat(120), &limits).is_ok());
    assert!(Project::check_desktop_adaptive_limits(&"가".repeat(121), &limits).is_err());
    assert!(Project::check_desktop_adaptive_limits("  ", &limits).is_err());
    assert!(Project::check_desktop_adaptive_limits("검토", &Value::Null).is_err());
    for (field, value) in [
        ("max_rounds", json!(0)), ("max_rules", json!(1.5)), ("memory_limit_mib", json!(127)),
        ("threshold_fraction", json!(0.0)), ("max_s11_complex_delta", json!(2.01)),
    ]
    {
        let mut invalid = limits.clone();
        invalid[field] = value;
        assert!(Project::check_desktop_adaptive_limits("검토", &invalid).is_err(), "{field}");
    }
}

/// @brief 봉인 자료와 다른 단면 또는 도중에 바뀐 전계는 거절하고 원문을 복원한 뒤에만 등록한다.
fn check_rejections(project: &mut Project, seed: &Value, command: Uuid)
{
    let state = project.root.join("state.json");
    let unchanged = fs::read(&state).unwrap();
    let limits = &seed["limits"];
    let mut changed = seed.clone();
    changed["selection"]["roi"]["v_count"] = json!(7);
    assert!(matches!(project.publish_desktop_adaptive_study(&changed, "변경", limits, command), Err(Error::Conflict(_))));
    let mut stale = seed.clone();
    stale["expected_revision"] = seed["source_revision"].clone();
    assert!(matches!(project.publish_desktop_adaptive_study(&stale, "이전", limits, command), Err(Error::Conflict(_))));
    let mut invalid = limits.clone();
    invalid["max_rounds"] = json!(0);
    assert!(project.publish_desktop_adaptive_study(seed, "잘못된 예산", &invalid, command).is_err());
    let mut insufficient = limits.clone();
    insufficient["memory_limit_mib"] = json!(128);
    assert!(Project::check_desktop_adaptive_limits("첫 격자", &insufficient).is_ok());
    assert!(matches!(project.publish_desktop_adaptive_study(seed, "첫 격자", &insufficient, command), Err(Error::Resource(_))));
    assert_eq!(fs::read(&state).unwrap(), unchanged);
    let relative = seed["seed_field"]["uri"].as_str().unwrap().strip_prefix("projects/Rust 실제 실행/").unwrap();
    let source = project.root.join(relative).canonicalize().unwrap();
    assert!(source.starts_with(&project.root));
    let original = fs::read(&source).unwrap();
    assert_eq!(sha256(&original), seed["seed_field"]["sha256"]);
    let mut changed = original.clone();
    changed[0] ^= 1;
    fs::write(&source, changed).unwrap();
    let rejected = project.publish_desktop_adaptive_study(seed, "손상", limits, command);
    fs::write(&source, original).unwrap();
    assert!(rejected.is_err());
    assert_eq!(fs::read(state).unwrap(), unchanged);
}

/// @brief 3 GHz 기준 실행의 검증된 영역으로 연구 한 건만 등록하고 재전송과 과거 결과를 대조한다.
#[test]
#[ignore = "TRACEWAVE_D21_ADAPTIVE 보존 사본과 네이티브 openEMS가 필요합니다."]
fn recorded_adaptive_registration_keeps_original_studies_and_replays_once()
{
    let base = PathBuf::from(std::env::var_os("TRACEWAVE_D21_ADAPTIVE").unwrap());
    let original = fs::read(base.join("state.json")).unwrap();
    assert_eq!(sha256(&original), "9d9c20feb31ae113df5f34cd52bfbe931c70e3403c4bdc8b11ffe86126ce7192");
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("Rust 실제 실행");
    copy_project(&base, &path);
    let mut project = Project::open(&path).unwrap();
    let head = project.head();
    let saved = project.saved_revision();
    let epoch = project.state.epoch.map(|value| (value.id, value.expires_at));
    let jobs = project.desktop_job_list();
    let count = project.state.study_receipts.len();
    let studies = serde_json::to_value(&project.state.studies).unwrap();
    let id = Uuid::parse_str("7caa5776-6e5b-491a-bf2b-87ae3d76ad76").unwrap();
    let seed = project.desktop_adaptive_seed(id).unwrap();
    assert_eq!(seed["expected_revision"], json!(head));
    assert_ne!(head, saved);
    assert_eq!(seed["source_memory_bytes"], 153_594_368);
    assert_eq!(seed["source_revision"], "c4befc78-add6-40c9-9688-11877d1d1699");
    assert_eq!(seed["source"]["artifact_id"], "f7e2c4ac-fae1-4124-84a3-1231c04959e1");
    assert_eq!(seed["selection"], json!({
        "monitor_id": "probe_electric", "component": "z", "frequency_index": 0,
        "plane": {"normal_axis": "z", "index": 0},
        "roi": {"u_start": 0, "u_count": 7, "v_start": 0, "v_count": 8}
    }));
    let command = Uuid::new_v4();
    check_rejections(&mut project, &seed, command);
    let name = "기준 전계 재검토";
    let mut limits = seed["limits"].clone();
    limits["max_rounds"] = json!(2);
    let created = project.publish_desktop_adaptive_study(&seed, name, &limits, command).unwrap();
    let new_id: Uuid = serde_json::from_value(created["study_id"].clone()).unwrap();
    assert_ne!(new_id, id);
    assert_eq!(created["state"], "ready");
    let after = fs::read(path.join("state.json")).unwrap();
    drop(project);

    let other = root.path().join("다른 사본").join("Rust 실제 실행");
    fs::create_dir(other.parent().unwrap()).unwrap();
    copy_project(&path, &other);
    let mut copy = Project::open(&other).unwrap();
    assert!(matches!(copy.publish_desktop_adaptive_study(&seed, name, &limits, command), Err(Error::Conflict(_))));
    assert_eq!(fs::read(other.join("state.json")).unwrap(), after);

    let mut reopened = Project::open(&path).unwrap();
    let report = reopened.saved_study_report(new_id).unwrap();
    assert_eq!(report["name"], name);
    assert_eq!(report["snapshot"]["revision_id"], seed["source_revision"]);
    assert_eq!(report["specification"]["field_adaptive"]["limits"], limits);
    for key in ["physical_region", "seed_field", "pin"]
    {
        assert_eq!(report["specification"]["field_adaptive"][key], seed[key]);
    }
    assert_eq!(reopened.publish_desktop_adaptive_study(&seed, name, &limits, command).unwrap(), created);
    assert!(matches!(reopened.publish_desktop_adaptive_study(&seed, "다른 이름", &limits, command), Err(Error::Conflict(_))));
    assert_eq!(reopened.state.study_receipts.len(), count + 1);
    assert_eq!(reopened.state.studies.len(), 4);
    let mut all = serde_json::to_value(&reopened.state.studies).unwrap();
    all.as_object_mut().unwrap().remove(&new_id.to_string());
    assert_eq!(all, studies);
    assert_eq!(reopened.head(), head);
    assert_eq!(reopened.saved_revision(), saved);
    assert_eq!(reopened.state.epoch.map(|value| (value.id, value.expires_at)), epoch);
    assert_eq!(reopened.desktop_job_list(), jobs);
    assert_eq!(reopened.study_sample_comparison(id, 1).unwrap()["rows"].as_array().unwrap().len(), 9);

    reopened.state.epoch = None;
    assert_eq!(reopened.publish_desktop_adaptive_study(&seed, name, &limits, command).unwrap(), created);
    reopened.state.study_receipts.get_mut(&command).unwrap().expires_at = 0;
    assert!(matches!(reopened.publish_desktop_adaptive_study(&seed, name, &limits, command),
        Err(Error::IdempotencyExpired(_))));
    assert_eq!(fs::read(path.join("state.json")).unwrap(), after);
    assert_eq!(fs::read(base.join("state.json")).unwrap(), original);
}

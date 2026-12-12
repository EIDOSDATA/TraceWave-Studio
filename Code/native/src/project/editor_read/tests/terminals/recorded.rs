//! @brief 436의 단자 교체 전후 승인 사본으로 이전 검사 개정과 현재의 기대 연결을 분리한다.

use super::*;
use crate::canonical::sha256;
use crate::project::recorded_fixture::open_copy;
use std::fs;
use std::path::Path;

mod excitation;

const ENVIRONMENT: &str = "TRACEWAVE_S11_TERMINALS";
const BEFORE: &str = "d6ecf51f-ea9a-4ea5-8112-3e410966c553";
const AFTER: &str = "4a2c5b98-980c-4c0a-a13a-d397f62a483a";
const SIGNAL: &str = "78cd7e70-ee9b-41d8-ac84-cb5098c8bb47";
const ARC: &str = "1e77bf97-8129-4029-b20f-7519810a7e2c";
const REFERENCE: &str = "18e60288-2409-4493-a270-d04789d64c95";

/// @brief 프로젝트 상위 폴더를 재현하되 원래 상태 파일의 해시를 확인한 사본만 연다.
fn recording(base: &Path, relative: &str, hash: &str) -> Result<Project>
{
    fs::create_dir_all(base.join(relative).parent().unwrap())?;
    Ok(open_copy(ENVIRONMENT, base, relative, hash))
}

/// @brief 현재 단자와 뒤집어 입력한 기대 관계만 연결하고 미지정 대상과 다른 도체 쌍은 제외한다.
fn expectations(report: &Value, revision: Uuid, signal: &str, ids: &[&str])
{
    assert_eq!(report["revision_id"], json!(revision));
    assert_eq!(report["terminal_ids"], json!([signal, REFERENCE]));
    let rules = report["expectations"].as_array().unwrap().iter()
        .map(|row| row["id"].as_str().unwrap()).collect::<Vec<_>>();
    assert_eq!(rules, ids);
}

/// @brief 승인 전 사본에서 양단을 재검사하고 신호만 바꿔 저장 전 검사 차단과 이전 결과 보존을 대조한다.
#[test]
#[ignore = "TRACEWAVE_S11_TERMINALS에 436의 급전 단자 교체 전후 승인 사본이 필요합니다."]
fn selected_signal_edit_keeps_the_checked_pair_and_replays_the_original_command() -> Result<()>
{
    let folder = tempfile::tempdir()?;
    let mut project = recording(folder.path(), "d14-기대연결-접촉/Rust",
        "a39c19d00044d15aef06df180f9211223eed41f82e50916c30e7007b57b35601")?;
    let port = Uuid::parse_str("8b985db8-7c43-48bd-8197-ea7cfa87ea19").unwrap();
    let initial = project.head();
    assert_eq!(initial.to_string(), BEFORE);
    let old = project.read_revision(initial)?;
    let all = project.desktop_check_saved_port_connection(initial, port, "all")?;
    let em = project.desktop_check_saved_port_connection(initial, port, "em")?;
    let both = ["0782dc4b-d632-40d9-ab19-e2c59a0d0ca1", "cd6a3d42-a0c3-47a0-9926-9ced482294e1"];
    expectations(&all, initial, SIGNAL, &both);
    expectations(&em, initial, SIGNAL, &both);
    assert_eq!(all["relation"], "connected");
    assert_eq!(em["relation"], "not_evaluated");
    assert!(em["actual_components"][0].is_null());
    let before = project.desktop_check_saved_port_input(initial, port)?;
    let excluded = terminal_issue(&before);
    assert_eq!(excluded["entity_ids"], json!([SIGNAL]));
    assert_eq!(excluded["field_paths"], json!([format!("ports.{port}"),
        format!("ports.{port}.positive_geometry_id"), format!("geometry.{SIGNAL}.include_in_em")]));
    let command = Uuid::parse_str("1e12f763-7afe-4edb-8890-425f258ace6d").unwrap();
    let invalid = json!({"positive_geometry_id":REFERENCE});
    let state = fs::read(project.root.join("state.json"))?;
    let rejected = project.apply_desktop_port_properties(initial, port, command, &invalid).unwrap_err();
    assert!(rejected.to_string().starts_with("E_PORT"));
    assert_eq!(fs::read(project.root.join("state.json"))?, state);

    let values = json!({"positive_geometry_id":ARC});
    let receipt = project.apply_desktop_port_properties(initial, port, command, &values)?;
    let next = receipt.new_revision;
    for id in [initial, next]
    {
        assert!(project.desktop_check_saved_port_connection(id, port, "all").is_err());
        assert!(project.desktop_check_saved_port_input(id, port).is_err());
    }
    assert_eq!(project.desktop_applied_port(next, port)?["connection_expectations"].as_array().unwrap().len(), 1);
    project.save(next)?;
    for scope in ["all", "em"]
    {
        let checked = project.desktop_check_saved_port_connection(next, port, scope)?;
        expectations(&checked, next, ARC, &["1df0c7c0-2975-4150-ac5d-de264569923f"]);
        assert_eq!(checked["relation"], "separated");
    }
    assert!(project.desktop_check_saved_port_connection(initial, port, "em").is_err());
    expectations(&em, initial, SIGNAL, &both);
    assert_eq!(project.read_revision(initial)?, old);
    let current = project.read_revision(next)?;
    assert_eq!(old["connections"], current["connections"]);
    assert_eq!(old["geometry"], current["geometry"]);
    let mut expected_port = old["ports"][0].clone();
    expected_port["positive_geometry_id"] = json!(ARC);
    assert_eq!(current["ports"][0], expected_port);
    assert_eq!(project.apply_desktop_port_properties(initial, port, command, &values)?, receipt);

    let mut approved = recording(folder.path(), "시안75 검수 d14-기대연결-접촉/Rust",
        "6475eceaedc782bc3b78da8bfeedde1a9671856cff0811fa1568ca095185d4cf")?;
    let saved = approved.saved_revision();
    assert_eq!(saved.to_string(), AFTER);
    let bytes = fs::read(approved.root.join("state.json"))?;
    let replay = approved.apply_desktop_port_properties(initial, port, command, &values)?;
    assert_eq!(replay.new_revision, saved);
    assert_eq!(approved.read_revision(saved)?["ports"], current["ports"]);
    assert_eq!(fs::read(approved.root.join("state.json"))?, bytes);
    Ok(())
}

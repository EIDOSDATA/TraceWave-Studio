//! @brief 같은 재료와 반환 도체를 쓰는 포트 사이에서 진단, 편집값 및 저장 개정을 구분한다.

use super::{FIRST, MATERIAL, P1, P2, RETURN, band, conductors, quantity, two_ports};
use crate::Project;
use crate::project::design_validation::{self, DesignPurpose};
use serde_json::json;
use uuid::Uuid;

/// @brief 양쪽 한계를 벗어난 P2만 차단하고 전체 검사의 재료 경로와 건수를 유지한다.
#[test]
fn material_limits_identify_both_edges_only_for_the_affected_port()
{
    let folder = tempfile::tempdir().unwrap();
    let document = two_ports();
    let project = Project::create(&folder.path().join("공유 반환"), &document).unwrap();
    let revision = project.head();
    let path = format!("materials.{MATERIAL}.validity_hz");
    let public = design_validation::validate(&document, DesignPurpose::Em).unwrap();
    assert_eq!(public["diagnostic_count"], 1);
    let row = &public["diagnostics"][0];
    assert_eq!(row["code"], "E_MATERIAL_RANGE");
    assert_eq!(row["field_paths"], json!([path]));
    assert_eq!(row["details"], json!({"field_path":path}));
    assert_eq!(row["entity_ids"], json!([]));

    let first = project.desktop_check_saved_port_input(revision, P1).unwrap();
    assert_eq!(first["project_diagnostic_count"], 1);
    assert_eq!(first["diagnostic_count"], 0);
    let second = project.desktop_check_saved_port_input(revision, P2).unwrap();
    assert_eq!(second["project_diagnostic_count"], 1);
    assert_eq!(second["port_input_diagnostic_count"], 1);
    assert_eq!(second["solver_port_diagnostic_count"], 0);
    let mut expected = row.clone();
    expected["field_paths"] = json!([path, format!("ports.{P2}.validity_hz.min"), format!("ports.{P2}.validity_hz.max")]);
    assert_eq!(second["diagnostics"], json!([expected]));
    assert_eq!(project.history_status().undo_count, 0);
}

/// @brief 같은 재료 진단 두 건을 하한 직접 입력과 상한 매개변수의 실제 원인별로 분리한다.
#[test]
fn shared_material_keeps_independent_direct_and_bound_edges()
{
    let folder = tempfile::tempdir().unwrap();
    let mut document = two_ports();
    let upper = Uuid::from_u128(65);
    document["parameters"][upper.to_string()] = json!({"id":upper,"name":"급전 상한",
        "quantity":quantity(5e9, "frequency", "MHz")});
    document["ports"][0]["validity_hz"] = band(0.5e9, 4e9);
    document["ports"][1]["validity_hz"] = band(1e9, 4e9);
    document["ports"][1]["validity_hz"]["max"] = json!({"parameter_id":upper});
    let project = Project::create(&folder.path().join("입력 구분"), &document).unwrap();
    let saved = project.desktop_saved_ports(project.head()).unwrap();
    assert_eq!(saved["ports"][0]["validity_hz"], json!({"min":0.5e9,"max":4e9}));
    assert_eq!(saved["ports"][1]["validity_hz"], json!({"min":1e9,"max":5e9}));
    for (id, limit) in [(P1, "min"), (P2, "max")]
    {
        let report = project.desktop_check_saved_port_input(project.head(), id).unwrap();
        assert_eq!(report["project_diagnostic_count"], 2);
        assert_eq!(report["port_input_diagnostic_count"], 1);
        assert_eq!(report["diagnostics"][0]["field_paths"], json!([
            format!("materials.{MATERIAL}.validity_hz"), format!("ports.{id}.validity_hz.{limit}")
        ]));
    }
}

/// @brief 한쪽 한계만 비운 경우 다른 급전의 한계나 재료의 범위를 대신 쓰지 않는다.
#[test]
fn missing_upper_bound_keeps_only_the_saved_lower_bound()
{
    let folder = tempfile::tempdir().unwrap();
    let mut document = two_ports();
    document["ports"][1]["validity_hz"]["max"] = json!({"value_si":null,"dimension":"frequency",
        "display_unit":"GHz","status":"missing","source_refs":[]});
    let project = Project::create(&folder.path().join("상한 미정"), &document).unwrap();
    let saved = project.desktop_saved_ports(project.head()).unwrap();
    assert_eq!(saved["ports"][1]["validity_hz"], json!({"min":0.5e9,"max":null}));
    assert_eq!(project.history_status().undo_count, 0);
}

/// @brief 수정 전 거절, 저장 전 후보, 재열기와 명령 재전송을 대조하고 출처와 과거 결과 등록을 보존한다.
#[test]
fn correcting_band_is_atomic_and_replays_after_reopen()
{
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("급전 적용");
    let mut project = Project::create(&path, &two_ports()).unwrap();
    let initial = project.head();
    let before = project.read_revision(initial).unwrap();
    for (changes, code) in [
        (json!({"resistance.value":"-1"}), "E_SCHEMA"),
        (json!({"validity_hz.min.value":"5"}), "E_SCHEMA"),
        (json!({"excitation_box.stop.1.value":"2"}), "E_PORT"),
        (json!({"direction.0":"2"}), "E_PORT")
    ]
    {
        let error = project.apply_desktop_port_properties(initial, P2, Uuid::new_v4(), &changes).unwrap_err();
        assert!(error.to_string().starts_with(code), "{error}");
        assert_eq!(project.head(), initial);
        assert_eq!(project.history_status().undo_count, 0);
    }
    let command = Uuid::new_v4();
    let values = json!({"validity_hz.min.value":"1","validity_hz.max.value":"4",
        "reference_plane":"새 기준면","resistance.value":"82.5"});
    let receipt = project.apply_desktop_port_properties(initial, P2, command, &values).unwrap();
    let next = receipt.new_revision;
    assert_eq!(receipt.changed_ids, vec![P2]);
    assert_eq!(project.saved_revision(), initial);
    assert_eq!(project.desktop_saved_ports(initial).unwrap()["ports"][1]["reference_plane"], "도체 접면");
    assert_eq!(project.desktop_applied_port(next, P2).unwrap()["reference_plane"], "새 기준면");
    assert_eq!(project.desktop_saved_ports(initial).unwrap()["ports"][1]["validity_hz"], json!({"min":0.5e9,"max":5e9}));
    assert_eq!(project.desktop_applied_port(next, P2).unwrap()["validity_hz"], json!({"min":1e9,"max":4e9}));
    assert!(project.desktop_check_saved_port_input(next, P2).is_err());
    assert!(project.desktop_check_saved_port_input(initial, P2).is_err());
    project.save(next).unwrap();
    drop(project);

    let mut project = Project::open(&path).unwrap();
    assert_eq!(project.apply_desktop_port_properties(initial, P2, command, &values).unwrap(), receipt);
    assert_eq!(project.head(), next);
    assert_eq!(project.saved_revision(), next);
    assert_eq!(project.history_status().undo_count, 1);
    assert_eq!(project.desktop_check_saved_port_input(next, P2).unwrap()["diagnostic_count"], 0);
    assert_eq!(project.desktop_saved_ports(next).unwrap()["ports"][1]["validity_hz"], json!({"min":1e9,"max":4e9}));
    let saved = project.read_revision(next).unwrap();
    assert_eq!(saved["ports"][0], before["ports"][0]);
    assert_eq!(saved["ports"][1]["resistance"], quantity(82.5, "impedance", "ohm"));
    assert_eq!(saved["ports"][1]["validity_hz"], band(1e9, 4e9));
    assert_eq!(saved["ports"][1]["excitation_box"], before["ports"][1]["excitation_box"]);
    assert_eq!(saved["extensions"], before["extensions"]);
    assert_eq!(project.read_revision(initial).unwrap(), before);
}

/// @brief 첫 급전의 아홉 미정 수량과 PCB 여기 제약을 별도로 세고 다른 단자나 저장본을 덮어쓰지 않는다.
#[test]
fn first_port_keeps_missing_quantities_separate_from_excitation_support()
{
    let folder = tempfile::tempdir().unwrap();
    let mut project = Project::create(&folder.path().join("첫 급전"), &conductors()).unwrap();
    let initial = project.head();
    let draft = project.desktop_new_port(initial, P1).unwrap();
    assert_eq!(draft["id"], json!(P1));
    let same = json!({"positive_geometry_id":FIRST,"reference_geometry_id":FIRST});
    let error = project.apply_desktop_new_port(initial, P1, Uuid::new_v4(), &same).unwrap_err();
    assert!(error.to_string().starts_with("E_PORT"));
    assert_eq!(project.head(), initial);
    let values = json!({"positive_geometry_id":FIRST,"reference_geometry_id":RETURN});
    let next = project.apply_desktop_new_port(initial, P1, Uuid::new_v4(), &values).unwrap().new_revision;
    assert_eq!(project.desktop_saved_ports(initial).unwrap()["ports"], json!([]));
    project.save(next).unwrap();
    let ports = project.desktop_saved_ports(next).unwrap();
    assert_eq!(ports["ports"][0]["validity_hz"], json!({"min":null,"max":null}));
    let report = project.desktop_check_saved_port_input(next, P1).unwrap();
    assert_eq!(report["port_input_diagnostic_count"], 9);
    assert_eq!(report["solver_port_diagnostic_count"], 1);
    assert_eq!(report["diagnostic_count"], 10);
    let paths = report["diagnostics"].as_array().unwrap().iter().filter(|row| row["code"] == "E_PORT")
        .map(|row| row["field_paths"][0].as_str().unwrap()).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(paths.len(), 9);
    assert!(paths.contains(format!("ports.{P1}.excitation_box.stop[2]").as_str()));
    assert!(paths.contains(format!("ports.{P1}.resistance").as_str()));
    assert!(project.desktop_new_port(next, P1).is_err());
}

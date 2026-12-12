//! @brief 명시적으로 채택한 목표만 정확한 평가 주파수를 사용하고 기존 선형 자료는 그대로 읽는다.

use super::{initial, settings};
use crate::project::{NativeCommand, design_edit::apply_design_archive, network_page::NetworkPage, study::native_pcb_settings};
use crate::{Error, Project};
use serde_json::{Value, json};
use uuid::Uuid;

/// @brief 동일 기준면·50 Ω의 합성 단일 포트로 정확히 일치하는 S11 표본 수만 비교한다.
fn assessment(band: &Value, axis: &Value) -> Value
{
    let port = Uuid::from_u128(4001);
    let count = axis.as_array().unwrap().len();
    let dataset = json!({
        "schema":"rfad.network-data/0.1","parameter_kind":"S","unit":"1",
        "port_ids":[port],"port_names":["P1"],"reference_planes":["급전면"],
        "frequency_hz":axis,"values_ri":vec![[[[0.1,0.0]]];count],"z0_ohm":vec![[[50.0,0.0]];count],
        "sample_status":vec![[["valid"]];count],"valid_mask":vec![[[true]];count],
        "wave_definition":"power","phasor_convention":"exp(+j*omega*t)",
        "current_orientation":["into_dut"],"port_modes":["single_ended"],"sample_origin":vec!["computed";count]
    });
    let target = json!({
        "id":Uuid::from_u128(4002),"revision_id":Uuid::from_u128(4003),"physical_mode":"radiating_rf",
        "port_id":port,"reference_plane":"급전면","reference_impedance":{"dimension":"impedance","value_si":50.0},
        "band":band,"source_refs":["공통 평가 원문"],
        "criteria":[{"metric":"s11_db","operator":"le","limit":{"value":-10.0,"unit":"dB"}}]
    });
    let context = json!({"frequency_policy":"exact_only","port_id":port,"target_port_id":port,"reference_plane":"급전면"});
    NetworkPage::decode(&dataset).unwrap().assess_target(&dataset, &target, &context, &Value::Null).unwrap()
}

/// @brief 같은 끝점과 개수라도 열거 순서가 다르면 기존 표본을 최근접으로 대체하지 않는다.
#[test]
fn adopting_a_linear_target_aligns_new_samples_without_relabeling_old_ones()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("선형 목표 주파수");
    let mut project = Project::create(&path, &initial()).unwrap();
    let values = json!({
        "name":"정확한 7점 대역", "sampling.kind":"linear","sampling.count":"7",
        "band.start.mode":"value","band.start.value":"2","band.start.unit":"GHz",
        "band.end.mode":"value","band.end.value":"4","band.end.unit":"GHz"
    });
    let new_target = project.create_desktop_target(project.head(), Uuid::new_v4(), None, &values, "선형 표본 대조").unwrap();
    let target: Uuid = serde_json::from_value(new_target["target_id"].clone()).unwrap();
    project.save(project.head()).unwrap();
    let condition = Uuid::new_v4();
    let original = settings(json!({"start":2.0e9,"stop":4.0e9,"count":7}));
    let first = project.create_desktop_solver_condition(project.head(), condition, "등간격 원본", &original).unwrap();
    let revision = first.new_revision;
    project.save(revision).unwrap();
    let document = project.read_revision(revision).unwrap();
    let band = &document["targets"][0]["band"];
    let preview = project.desktop_solver_target_comparison(revision, condition, Some(target)).unwrap();
    let candidate = &preview["candidate"];
    let old_axis = &native_pcb_settings(&original, "기존 선형").unwrap()["frequency_hz"];
    let new_axis = &native_pcb_settings(&settings(candidate.clone()), "정확한 목표").unwrap()["frequency_hz"];
    assert_eq!(new_axis, &candidate["points"]);
    assert_eq!(old_axis[5].as_f64().unwrap().next_up(), new_axis[5].as_f64().unwrap());
    let old = assessment(band, old_axis);
    assert_eq!(old["criteria"][0]["coverage"]["missing"], 1);
    assert_eq!(old["criteria"][0]["points"][5]["status"], "not_evaluated");
    let result = assessment(band, new_axis);
    assert_eq!(result["criteria"][0]["coverage"]["available"], 7);
    assert_eq!(result["status"], "conditional");
    assert_eq!(result["continuous_band_verified"], false);
    let command = Uuid::new_v4();
    let applied = project.apply_desktop_solver_target_band(revision, condition, target, command, "목표 7점").unwrap();
    project.save(applied.new_revision).unwrap();
    drop(project);
    let mut project = Project::open(&path).unwrap();
    assert_eq!(project.apply_desktop_solver_target_band(revision, condition, target, command, "목표 7점").unwrap(), applied);
    assert_eq!(project.read_revision(revision).unwrap(), document);
    let saved = project.read_revision(applied.new_revision).unwrap();
    let records = super::super::records(&saved);
    assert_eq!(records[0]["settings"], original);
    assert_eq!(records[1]["settings"]["frequency_hz"], *candidate);
    assert_eq!(saved["targets"], document["targets"]);
    let receipt = project.edit_receipts().find(|entry| entry.command_id == command).unwrap();
    let Some(NativeCommand::Design { forward, .. }) = &receipt.native_command else
    {
        panic!("채택한 대역의 보존 명령이 없습니다.");
    };
    let mut legacy = forward.clone();
    legacy["payload"]["record"]["settings"]["frequency_hz"] = original["frequency_hz"].clone();
    apply_design_archive(&document, &legacy, &Value::Null).unwrap();
    let mut invalid = forward.clone();
    invalid["payload"]["record"]["settings"]["frequency_hz"]["points"][5] = old_axis[5].clone();
    assert!(matches!(apply_design_archive(&document, &invalid, &Value::Null), Err(Error::Integrity(_))));
}

/// @brief 목표와 해석의 모든 표본이 이미 같다면 기존 선형 설정의 원문을 유지한다.
#[test]
fn identically_generated_points_keep_their_linear_method()
{
    let root = tempfile::tempdir().unwrap();
    let mut project = Project::create(&root.path().join("등간격 유지"), &initial()).unwrap();
    let values = json!({
        "name":"일치하는 17점", "sampling.kind":"linear","sampling.count":"17",
        "band.start.mode":"value","band.start.value":"2.2","band.start.unit":"GHz",
        "band.end.mode":"value","band.end.value":"3.8","band.end.unit":"GHz"
    });
    let created = project.create_desktop_target(project.head(), Uuid::new_v4(), None, &values, "등간격 유지").unwrap();
    let target = serde_json::from_value(created["target_id"].clone()).unwrap();
    project.save(project.head()).unwrap();
    let condition = Uuid::new_v4();
    let axis = json!({"start":2.2e9,"stop":3.8e9,"count":17});
    let saved = project.create_desktop_solver_condition(project.head(), condition, "기준", &settings(axis.clone())).unwrap();
    project.save(saved.new_revision).unwrap();
    let comparison = project.desktop_solver_target_comparison(saved.new_revision, condition, Some(target)).unwrap();
    assert_eq!(comparison["candidate"], axis);
    assert_eq!(comparison["comparison"]["method"], false);
    assert_eq!(comparison["comparison"]["changed_points"], 0);
}

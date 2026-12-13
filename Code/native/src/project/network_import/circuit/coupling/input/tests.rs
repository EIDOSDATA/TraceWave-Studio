//! @brief 복소 표본과 진단의 구별, 등록 파일 바꿔치기와 이전 개정의 차단을 확인한다.

use super::{load_sign, report};
use crate::{Error, NetworkFileFormat, Project, SelectedNetworkFile};
use serde_json::{Value, json};
use std::fs;
use uuid::Uuid;

/// @brief 누락·특이값과 주파수별 기준 임피던스가 다른 고정 자료다.
fn rows() -> Value
{
    json!({
        "schema":"rfad.network-data/0.1", "parameter_kind":"S", "unit":"1",
        "port_ids":[Uuid::from_u128(42)], "port_names":["급전"], "reference_planes":["부하"],
        "port_modes":["single_ended"], "current_orientation":["into_dut"],
        "wave_definition":"power", "phasor_convention":"exp(-j*omega*t)",
        "frequency_hz":[0.0, 1e9, 2e9], "z0_ohm":[[[25.,0.]], [[50.,0.]], [[75.,0.]]],
        "values_ri":[[[[0.1,0.2]]], [[null]], [[null]]],
        "valid_mask":[[[true]], [[false]], [[false]]],
        "sample_status":[[["valid"]], [["missing"]], [["singular"]]],
        "sample_origin":["imported","imported","imported"]
    })
}

/// @brief 축 중복은 무결성 오류이고, 미기록과 미정 조건은 원문 표본에 그대로 남는다.
#[test]
fn distinguishes_unrecorded_samples_and_invalid_references()
{
    let mut input = rows();
    assert_eq!(load_sign(&input).unwrap(), -1.0);
    let available = report(&input).unwrap();
    assert_eq!(available["count"], 3);
    assert_eq!(available["valid"], 1);
    assert_eq!(available["missing"], 1);
    assert_eq!(available["other_invalid"], 1);
    assert!(available["first_bad_reference"].is_null());
    assert!(available["basis_issue"].is_null());
    input["z0_ohm"][2][0] = json!([75., 0.5]);
    input["phasor_convention"] = json!("unknown");
    let restricted = report(&input).unwrap();
    assert_eq!(restricted["first_bad_reference"], 3);
    assert!(restricted["basis_issue"].as_str().unwrap().contains("시간"));
    input["frequency_hz"][2] = json!(1e9);
    assert!(report(&input).is_err());
}

/// @brief 가져온 파일·정규 파일을 독립 프로젝트 안에서 한 바이트씩 변경해 열람 검사를 반복한다.
#[test]
fn desktop_input_rechecks_registered_files_and_pin()
{
    let base = tempfile::tempdir().unwrap();
    let initial = serde_json::from_slice(include_bytes!("../../../../../../tests/fixtures/initial.json")).unwrap();
    let mut project = Project::create(&base.path().join("입력 검토"), &initial).unwrap();
    let path = base.path().join("검수.s1p");
    fs::write(&path, "# GHz S RI R 50\n1 0.13 -0.02\n").unwrap();
    let file = SelectedNetworkFile::open(path).unwrap();
    let review = project.preview_selected_network_file(&file, NetworkFileFormat::Touchstone).unwrap();
    let source = project.apply_selected_network_file(&file, NetworkFileFormat::Touchstone, &review, Uuid::new_v4()).unwrap();
    let pin = &project.describe_result(&source).unwrap()["pin"];
    let entry = project.pinned_network_record(&source, pin).unwrap();
    let before = fs::read(project.root.join("state.json")).unwrap();
    let initial = project.inspect_desktop_matching_input(&source, pin).unwrap();
    assert_eq!(initial["raw_verified"], true);
    assert_eq!(initial["hdf5_verified"], true);
    for key in ["raw", "normalized_hdf5"]
    {
        let stored = project.root.join(entry[key]["uri"].as_str().unwrap());
        let preserved = fs::read(&stored).unwrap();
        let mut damaged = preserved.clone();
        damaged[0] ^= 1;
        fs::write(&stored, damaged).unwrap();
        assert!(matches!(project.inspect_desktop_matching_input(&source, pin), Err(Error::Integrity(_))));
        fs::write(&stored, preserved).unwrap();
    }
    let mut changed = source.clone();
    changed["revision_id"] = json!(Uuid::new_v4());
    assert!(matches!(project.inspect_desktop_matching_input(&changed, pin), Err(Error::Conflict(_))));
    assert_eq!(project.inspect_desktop_matching_input(&source, pin).unwrap(), initial);
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), before);
}

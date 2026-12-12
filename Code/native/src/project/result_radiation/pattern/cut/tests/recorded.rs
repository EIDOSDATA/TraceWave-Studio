//! @brief 436의 두 승인 실행을 독립 사본에서 열고 공개 편파 표와 방사 절단면을 대조한다.

use super::RadiationObservable;
use crate::Project;
use crate::project::recorded_fixture::open_copy;
use serde_json::json;
use std::fs;
use std::path::Path;

/// @brief 승인 당시의 저장 개정과 파일 해시를 확인한 뒤 별도 경로에서 결과를 읽는다.
fn open_recording(base: &Path, name: &str, digest: &str) -> Project
{
    open_copy("TRACEWAVE_D22_CUT", base, name, digest)
}

/// @brief 선택한 주파수와 θ 행에서 네 방향의 진폭과 원래 dB를 표시 반올림 전에 비교한다.
fn compare_cut(project: &Project, run: &str, revision: &str, frequency: usize, plane: usize)
    -> [(f64, f64); 4]
{
    let state = fs::read(project.root.join("state.json")).unwrap();
    let source = json!({"kind":"solver", "artifact_id":run});
    let detail = project.describe_result(&source).unwrap();
    assert_eq!(detail["source_revision"]["id"], revision);
    let pin = &detail["pin"];
    let pattern = project.read_pinned_radiation_pattern(&source, pin, frequency, RadiationObservable::Total).unwrap();
    let request = json!({"frequency_index":frequency, "theta_offset":1, "theta_limit":1, "display_scale":"db_amplitude"});
    let page = project.read_pinned_radiation(&source, pin, &request).unwrap();
    assert_eq!(page["pin"], *pin);
    assert_eq!(page["frequency_index"], frequency);
    assert_eq!(page["frequency_hz"][frequency].as_f64(), Some([2.5e9, 2.8e9][frequency]));
    assert_eq!(page["theta_deg"][0].as_f64(), Some([5., 30.][frequency]));
    assert_eq!(page["theta_deg"][0].as_f64(), Some(pattern.theta_deg[1]));
    assert_eq!(page["interpolation"], "none");
    assert_eq!(page["physics_validated"], false);
    assert_eq!(page["absolute_power_w"], json!(null));
    let indices = pattern.cut_phi_indices(plane).unwrap().map(Option::unwrap);
    let directions = indices.map(|index| pattern.phi_deg[index]);
    let expected = [[5., 95., 185., 275.], [0., 90., 180., 270.]];
    assert_eq!(directions, expected[frequency]);
    let values = indices.map(|index|
    {
        assert_eq!(page["phi_deg"][index].as_f64(), Some(pattern.phi_deg[index]));
        let sample = pattern.sample(1, index).unwrap();
        let point = &page["projection"][0][index];
        assert_eq!(point["amplitude"].as_f64(), Some(sample.normalized_amplitude));
        assert_eq!(point["db"].as_f64(), sample.decibels);
        (sample.normalized_amplitude, sample.decibels.unwrap())
    });
    assert_eq!(fs::read(project.root.join("state.json")).unwrap(), state);
    values
}

/// @brief 2.5 GHz에서 5° 절단면의 양쪽과 2.8 GHz에서 30° 행의 네 방향을 다시 읽는다.
#[test]
#[ignore = "436 방사 절단면 승인 사본 Rust와 격자 방사 연구가 필요합니다."]
fn approved_cuts_match_the_pinned_polarization_pages()
{
    let root = tempfile::tempdir().unwrap();
    let first = open_recording(root.path(), "Rust",
        "55e8d2a5c5622f3bfc8a8b52c041b4fd17b2c8d93727b0c5b308e5de79b0f1ae");
    let values = compare_cut(&first, "dac41227-1d0d-4f5f-b487-d479ca358cd5",
        "f77d73f9-06e8-40ed-9320-530031eb4b84", 0, 1);
    assert_eq!(format!("{:.8}", values[0].0), "0.99991014");
    assert_eq!(format!("{:.8}", values[0].1), "-0.00078055");
    assert_eq!(format!("{:.8}", values[2].0), "0.98894775");
    assert_eq!(format!("{:.8}", values[2].1), "-0.09653303");
    let second = open_recording(root.path(), "격자 방사 연구",
        "d24124950df0a36c4a8c6e0ca1e9b0f03d5eff0b63624f1bb6779793da5c8540");
    let values = compare_cut(&second, "393874f0-eda9-43a6-a51b-5002e63d7fdb",
        "1a3c9963-8fa1-4dd2-b315-f84e17d1fbe1", 1, 0);
    assert_eq!(values.map(|(value, _)| format!("{value:.8}")),
        ["0.90337609", "0.92689768", "0.86535359", "0.93353168"]);
}

//! @brief 연구 화면의 선택 상태, 요청 변환과 입력 오류 복귀 위치를 회귀 검사한다.

use super::{Controls, FREQUENCY, LOSS, Output, RECORD_FIELDS, RESIDUAL, Selection, request};
use serde_json::json;
use tracewave_core::Error;

/// @brief 둘째 칸을 비운 뒤 셋째 칸에서 대역을 초과하면 코어 배열의 두 번째 오류를 셋째 칸에 연결한다.
#[test]
fn sparse_frequency_round_trip_keeps_the_visible_field()
{
    let mut settings = json!({"grid_mm":0.8});
    let values = ["3.2", "  ", "3.9"];
    request::apply(&mut settings, Some(["3.2", "  ", "3.9", "30", "30", "  "]), None).unwrap();
    assert_eq!(settings, json!({
        "grid_mm":0.8, "radiation":{"frequency_hz":[3.2e9,3.9e9], "theta_step_deg":30, "phi_step_deg":30}
    }));
    assert_eq!(request::error_field(FREQUENCY, values), Some(0));
    assert_eq!(request::error_field("settings.radiation.frequency_hz[1]", values), Some(2));
    assert_eq!(request::error_field("settings.radiation.frequency_hz[1]", ["3.2", "3.4", "3.9"]), Some(1));
    assert_eq!(request::error_field("settings.radiation.frequency_hz[2]", ["3.2", "3.4", "3.9"]), Some(2));
}

/// @brief 숫자 변환 오류는 첫 칸 누락과 선택 칸 오류를 구분하고 기존 설정을 수정하지 않는다.
#[test]
fn numeric_errors_keep_source_and_input_positions()
{
    let source = json!({"radiation":{"frequency_hz":[3e9]}, "power_balance":{"max_relative_residual":0.03}});
    for (index, value) in [(0, " "), (1, "주파수"), (2, "NaN"), (3, "30.5"), (4, "-1"), (5, "무한")]
    {
        let mut settings = source.clone();
        let mut inputs = ["3.2", "", "3.6", "30", "30", "4"];
        inputs[index] = value;
        let error = request::apply(&mut settings, Some(inputs), None).unwrap_err();
        let Error::FieldContext { path, .. } = error else
        {
            panic!("입력 위치가 필요합니다.");
        };
        assert_eq!(path, RECORD_FIELDS[index].2);
        assert_eq!(request::error_field(path, [inputs[0], inputs[1], inputs[2]]), Some(index));
        assert_eq!(settings, source);
    }
    let mut settings = source.clone();
    let error = request::apply(&mut settings, None, Some("오류")).unwrap_err();
    assert!(matches!(error, Error::FieldContext { path: RESIDUAL, .. }));
    assert_eq!(request::error_field(RESIDUAL, ["", "", ""]), Some(6));
    assert_eq!(request::error_field(LOSS, ["", "", ""]), Some(6));
    assert_eq!(request::error_field("settings.mesh_policy", ["", "", ""]), None);
    assert_eq!(settings, source);
}

/// @brief 손실 요청 해제는 방사 기록과 원본의 다른 입력을 바꾸지 않는다.
#[test]
fn removing_loss_keeps_requested_surface_and_original_settings()
{
    let mut settings = json!({"max_timesteps":12345});
    let far = ["3.2", "", "", "30", "30", "4"];
    request::apply(&mut settings, Some(far), Some("0.02")).unwrap();
    let surface = json!({"frequency_hz":[3.2e9], "theta_step_deg":30, "phi_step_deg":30, "box_clearance_mm":4});
    assert_eq!(settings["radiation"], surface);
    assert_eq!(settings["power_balance"], json!({"max_relative_residual":0.02}));
    request::apply(&mut settings, Some(far), None).unwrap();
    assert_eq!(settings, json!({"max_timesteps":12345, "radiation":surface}));
    request::apply(&mut settings, None, None).unwrap();
    assert_eq!(settings, json!({"max_timesteps":12345}));
}

/// @brief 같은 기록을 다시 요청해도 이전 요청은 거절하고 반대쪽 입력은 유지한다.
#[test]
fn toggles_expire_only_the_changed_recording_column()
{
    for (output, other) in [(Output::Radiation, Output::Loss), (Output::Loss, Output::Radiation)]
    {
        let mut controls = Controls::new();
        let mut selected = Selection::from_settings(&json!({"radiation":{}, "power_balance":{}}));
        let initial = selected;
        let old = controls.request(output);
        let preserved = controls.request(other);
        assert!(!controls.toggle(output, old, &mut selected, true));
        assert!(controls.toggle(output, old, &mut selected, false));
        let off = controls.request(output);
        assert_ne!(old, off);
        assert!(controls.toggle(output, off, &mut selected, false));
        assert!(!controls.toggle(output, old, &mut selected, false));
        assert!(selected == initial);
        assert_eq!(controls.request(other), preserved);
    }
}

/// @brief 조합 중에는 어느 쪽도 전환하지 않으며 기록 요청을 실측이나 정확도 합격으로 표시하지 않는다.
#[test]
fn composing_blocks_either_toggle_and_summary_separates_verification()
{
    let mut selected = Selection::from_settings(&json!({"radiation":{}, "power_balance":{}}));
    for kind in [Output::Radiation, Output::Loss]
    {
        assert!(!selected.toggle(kind, true));
        assert_eq!(selected.summary(), ["기록 요청", "기록 요청", "별도 검증 필요", "미정 · 미검증"]);
    }
    assert!(selected.toggle(Output::Loss, false));
    assert_eq!(selected.summary(), ["기록 요청", "요청 안 함", "별도 검증 필요", "미정 · 미검증"]);
    assert!(selected.toggle(Output::Radiation, false));
    assert_eq!(selected.summary(), ["요청 안 함", "요청 안 함", "별도 검증 필요", "미정 · 미검증"]);
    assert!(selected.toggle(Output::Loss, false));
    assert_eq!(selected.summary(), ["요청 안 함", "기록 요청", "별도 검증 필요", "미정 · 미검증"]);
}

/// @brief 방사 탭을 다시 연 뒤에는 두 열 모두 종전 요청으로 초안이나 선택을 바꿀 수 없다.
#[test]
fn reopened_recording_rejects_both_prior_column_requests()
{
    let mut controls = Controls::new();
    let prior = [Output::Radiation, Output::Loss].map(|output| (output, controls.request(output)));
    controls.renew();
    let mut selection = Selection::from_settings(&json!({"radiation":{}, "power_balance":{}}));
    let initial = selection;
    for (output, request) in prior
    {
        assert_ne!(request, controls.request(output));
        assert!(!controls.toggle(output, request, &mut selection, false));
        assert!(selection == initial);
    }
    let current = controls.request(Output::Loss);
    assert!(controls.toggle(Output::Loss, current, &mut selection, false));
    assert_eq!(selection.summary()[..2], ["기록 요청", "요청 안 함"]);
}

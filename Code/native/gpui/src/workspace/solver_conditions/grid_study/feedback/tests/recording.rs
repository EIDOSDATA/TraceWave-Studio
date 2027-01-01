//! @brief 빈 주파수 칸과 방사·손실 오류의 검사 순서에 따른 안내를 검증한다.

use super::{Error, Feedback, StudyValues, Target};
use serde_json::json;
use tracewave_core::DesktopStudyInput;

/// @brief 실제 대역과 각도 조건을 사용해 입력 교정 시 호출하는 코어 검사까지 검증한다.
fn recorded(samples: serde_json::Value) -> StudyValues
{
    StudyValues
    {
        specification: json!({"settings":{
            "frequency_hz":{"start":2.2e9,"stop":3.8e9,"count":17},
            "grid_mm":0.8,"air_padding_mm":18.0,"curve_tolerance_mm":0.025,
            "max_timesteps":12000,"end_criterion":0.0001,
            "radiation":{"frequency_hz":samples,"theta_step_deg":30,"phi_step_deg":30,"box_clearance_mm":4.0}
        }}),
        timeout: 95.0,
    }
}

/// @brief 같은 두 표본의 오류라도 빈칸을 옮기면 실제 입력한 칸으로 경고가 이동해야 한다.
#[test]
fn sparse_recording_uses_the_current_slot_until_the_problem_is_fixed()
{
    let bad = recorded(json!([3.2e9, 3.9e9]));
    let error = DesktopStudyInput::validate_conditions(&bad.specification["settings"], bad.timeout).unwrap_err();
    let feedback = Feedback::rejection(&error, bad);
    for hz in [3.9e9, 3.2e9, 3.1e9]
    {
        let draft = Ok(recorded(json!([3.2e9, hz])));
        let value = (hz / 1e9_f64).to_string();
        let third = feedback.current(Some(&draft), false, ["3.2", "  ", &value]).unwrap();
        assert_eq!(third.target, Target::Recording(2));
        assert!(third.text.contains("주파수 3") && third.text.contains("2.2~3.8 GHz"));
        let second = feedback.current(Some(&draft), false, ["3.2", &value, ""]).unwrap();
        assert_eq!(second.target, Target::Recording(1));
        assert!(feedback.current(Some(&draft), true, ["3.2", &value, ""]).is_none());
    }
    let fixed = Ok(recorded(json!([3.2e9, 3.8e9])));
    assert!(feedback.current(Some(&fixed), false, ["3.2", "", "3.8"]).is_none());
}

/// @brief 이전 표본이 상한에 닿으면 더 큰 값을 요구하지 않고 앞 칸과 비울 칸을 구별한다.
#[test]
fn upper_limit_has_an_actionable_alternative()
{
    let draft = Ok(recorded(json!([3.8e9, 3.8e9])));
    let issue = Feedback::Input.current(Some(&draft), false, ["3.8", "", "3.8"]).unwrap();
    assert!(issue.text.contains("상한 3.8 GHz") && issue.text.contains("주파수 3 칸을 비우세요"));
    assert!(!issue.text.contains("보다 큰"));
}

/// @brief 시간 한도, 독립 손실, 방사 오류를 연구 접수와 같은 순서로 하나씩 해제한다.
#[test]
fn budget_and_loss_blocking_precede_radiation()
{
    let mut input = recorded(json!([3.2e9, 3.1e9]));
    input.specification["settings"]["power_balance"] = json!({"max_relative_residual":0.02});
    input.timeout = 0.0;
    let values = ["3.2", "", "3.1"];
    let mut draft = Ok(input);
    let problem = Feedback::Input.current(Some(&draft), false, values).unwrap();
    assert_eq!(problem.target, Target::Timeout);
    assert!(problem.text.contains("시간 한도"));
    draft.as_mut().unwrap().timeout = 95.0;
    let loss = Feedback::Input.current(Some(&draft), false, values).unwrap();
    assert_eq!(loss.target, Target::Recording(6));
    assert!(loss.text.contains("해제"));
    draft.as_mut().unwrap().specification["settings"].as_object_mut().unwrap().remove("power_balance");
    let last = Feedback::Input.current(Some(&draft), false, values).unwrap();
    assert_eq!(last.target, Target::Recording(2));
}

/// @brief 숫자 형식 오류는 실제 칸 번호를 사용하고 경로와 오류 코드 대신 단위를 표시한다.
#[test]
fn conversion_errors_use_original_slot_and_units()
{
    for (index, path, hint) in [(0, "settings.radiation.frequency_hz", "주파수 1"),
        (2, "settings.radiation.frequency_hz[2]", "주파수 3"), (3, "settings.radiation.theta_step_deg", "극각"),
        (4, "settings.radiation.phi_step_deg", "방위각"), (5, "settings.radiation.box_clearance_mm", "mm"),
        (6, "settings.power_balance.max_relative_residual", "잔차")]
    {
        let value = Err(Error::FieldContext { path, cause: Box::new(Error::Unit("수치")) });
        let issue = Feedback::Input.current(Some(&value), false, ["", "", "가"]).unwrap();
        assert_eq!(issue.target, Target::Recording(index));
        assert!(issue.text.contains(hint) && !issue.text.contains("settings.") && !issue.text.contains('/'));
    }
}

/// @brief 실행 한도 안쪽과 바깥을 절삭 없이 구별하고 다음 입력으로 넘어간 뒤에는 경고를 지운다.
#[test]
fn candidate_timeout_accepts_only_positive_values_through_the_execution_limit()
{
    let upper = DesktopStudyInput::MAX_CASE_TIMEOUT_SECONDS as f64;
    let mut checked = recorded(json!([3.2e9]));
    for timeout in [f64::NAN, f64::NEG_INFINITY, f64::INFINITY, 0.0, -1.0, upper + 0.01]
    {
        checked.timeout = timeout;
        let draft = Ok(checked);
        let issue = Feedback::Input.current(Some(&draft), false, ["3.2", "", ""]).unwrap();
        assert_eq!(issue.target, Target::Timeout);
        assert!(issue.text.contains(&format!("{upper}초")));
        checked = draft.unwrap();
    }
    for timeout in [0.01, 95.0, upper]
    {
        checked.timeout = timeout;
        let draft = Ok(checked);
        assert!(Feedback::Input.current(Some(&draft), false, ["3.2", "", ""]).is_none());
        checked = draft.unwrap();
    }
}

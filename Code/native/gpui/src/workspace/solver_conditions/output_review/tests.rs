//! @brief 저장 출력의 지원 여부, 시간 한도, 실제 종료 기록과 선택 입력의 분리를 검증한다.

use super::{evidence::{earlier, terminations}, layout::{preview_id, target_ratio}, supported};
use uuid::Uuid;

use super::{time_overrun, time_range, time_warning};
use serde_json::json;

/// @brief 급전 수가 다른 두 추정과 경곗값을 대조하고 누락값을 0초로 표시하지 않는다.
#[test]
fn mesh_range_and_plan_limit_share_the_same_estimate()
{
    let mut cost = json!({"wall_seconds_low":132.82, "wall_seconds_high":398.46, "plan_wall_limit_seconds":240});
    assert_eq!(time_range(&cost), "132.82–398.46 초");
    assert_eq!(time_overrun(&cost), Some("초과 가능"));
    cost["wall_seconds_low"] = json!(240);
    assert_eq!(time_overrun(&cost), Some("초과 가능"));
    cost["wall_seconds_low"] = json!(294.78);
    cost["wall_seconds_high"] = json!(884.33);
    assert_eq!(time_overrun(&cost), Some("예상 하한도 초과"));
    cost["wall_seconds_low"] = json!(null);
    assert_eq!(time_range(&cost), "미정");
    assert_eq!(time_overrun(&cost), Some("초과 가능"));
}

/// @brief 급전별 제한과 전체 실행 한도를 구분하고 경곗값이나 미정값에서 초과로 단정하지 않는다.
#[test]
fn time_warning_needs_both_plan_limit_and_higher_upper_estimate()
{
    let mut report = json!({"execution_estimate":{
        "wall_seconds_high":240, "excitation_wall_limit_seconds":120
    }});
    let id = "solver-input-time-review";
    assert!(time_warning(&report, id).is_none());
    report["execution_estimate"]["plan_wall_limit_seconds"] = json!(240);
    assert!(time_warning(&report, id).is_none());
    report["execution_estimate"]["wall_seconds_high"] = json!(398.46);
    assert!(time_warning(&report, id).is_some());
    report["execution_estimate"]["wall_seconds_high"] = json!(null);
    assert!(time_warning(&report, id).is_none());
}

/// @brief 선택한 저장 값에서 출력 요청과 차단 상태를 얻되 미정 비율은 계산하지 않는다.
#[test]
fn requested_recordings_remain_distinct_from_supported_preparation()
{
    let mut condition = json!({"settings":{"max_timesteps":20000, "end_criterion":0.0001}});
    assert_eq!(preview_id(&condition["settings"]), "solver-output-budget-open");
    assert_eq!(target_ratio(&condition["settings"]), "0.0001 · -40.00 dB");
    assert_eq!(target_ratio(&json!({})), "미정");
    condition["settings"]["field_probe"] = json!({"frequency_hz":3e9});
    assert_eq!(preview_id(&condition["settings"]), "solver-field-preview-open");
    condition["settings"]["radiation"] = json!({"frequency_hz":[2.8e9, 3.4e9]});
    assert_eq!(preview_id(&condition["settings"]), "solver-output-preview-open");
    assert!(supported(&condition));
    condition["settings"]["power_balance"] = json!({"max_relative_residual":0.02});
    assert_eq!(preview_id(&condition["settings"]), "solver-loss-preview-open");
    assert!(!supported(&condition));
}

/// @brief 명시적이면서 다른 개정인 완료 해석만 과거 결과로 선택한다.
#[test]
fn earlier_result_must_have_a_distinct_revision_and_a_solver_source()
{
    let saved = Uuid::from_u128(11);
    let old = Uuid::from_u128(12);
    let id = Uuid::from_u128(13);
    let run = Uuid::from_u128(14);
    let records = [
        json!({"id":id,"revision":saved,"state":"completed","solver_run":run}),
        json!({"id":id,"revision":old,"state":"failed","solver_run":run}),
        json!({"id":id,"state":"completed","solver_run":run}),
        json!({"id":id,"revision":old,"state":"completed"}),
        json!({"id":id,"revision":old,"state":"completed","solver_run":run}),
    ];
    assert_eq!(earlier(&records[..4], saved), None);
    assert_eq!(earlier(&records, saved), Some((id, old)));
}

/// @brief 결과가 없는 미도달 작업에는 오류에 남은 당시 상한만 쓰며 취소는 미도달로 추정하지 않는다.
#[test]
fn recorded_limits_are_read_from_the_requested_task_only()
{
    let mut job = json!({"state":"completed", "native_termination":{"runs":[{"max_timesteps":20000,"timesteps":3002}]},
        "events":[{"error":{"details":{"native_termination":{"max_timesteps":1000,"timesteps":1000}}}}]});
    assert_eq!(terminations(&job)[0]["timesteps"], 3002);
    job["state"] = json!("failed");
    assert_eq!(terminations(&job)[0]["max_timesteps"], 1000);
    job["state"] = json!("cancelled");
    assert!(terminations(&job).is_empty());
    assert!(terminations(&json!({"state":"completed"})).is_empty());
}

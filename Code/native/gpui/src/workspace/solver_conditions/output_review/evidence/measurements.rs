//! @brief 원래 실행의 게시 자료와 급전별 종료 근거를 읽는다.

use super::super::{Div, Value, div, label, rgb, rows, shown, table_with_spans, text, uuid};
use gpui::prelude::*;
use serde_json::json;
use tracewave_core::Project;
use uuid::Uuid;

/// @brief 조회된 기록 선언만 표시한다. 봉인 참조가 유실되면 조회 오류를 그대로 남긴다.
pub(super) fn recordings(project: &Project, last: &Value, revision: Uuid) -> String
{
    let result = &last["operation_result"];
    if last["state"] != "completed" || !result["normalized_result"].is_object()
    {
        return "이 작업의 게시 결과 없음".to_owned();
    }
    let Some(run) = uuid(&result["artifact_id"]) else
    {
        return "게시한 실행 ID 미기록".to_owned();
    };
    if uuid(&last["run_id"]) != Some(run) || uuid(&result["snapshot"]["revision_id"]) != Some(revision)
    {
        return "실행 ID 또는 입력 개정 불일치".to_owned();
    }
    let detail = match project.describe_result(&json!({"kind":"solver", "artifact_id":run}))
    {
        Ok(detail) => detail,
        Err(error) => return format!("게시 자료 조회 오류 · {error}"),
    };
    if uuid(&detail["source_revision"]["id"]) != Some(revision)
    {
        return "게시 자료의 원래 입력 개정 불일치".to_owned();
    }
    let state = |key: &str| match detail["available_views"][key].as_bool()
    {
        Some(true) => "기록",
        Some(false) => "미기록",
        None => "미정",
    };
    format!("게시 자료 · 포트 {} · 필드 {} · 방사 {}", state("network"), state("field"), state("radiation"))
}

/// @brief 에너지 미도달은 오류에 남은 기록에서만, 완료는 봉인한 작업 기록에서만 읽는다.
pub(in crate::workspace::solver_conditions::output_review) fn terminations(detail: &Value) -> &[Value]
{
    match detail["state"].as_str()
    {
        Some("completed") => rows(&detail["native_termination"]["runs"]),
        Some("failed") => rows(&detail["events"]).last()
            .and_then(|event| event["error"]["details"].get("native_termination"))
            .filter(|item| item.is_object()).map(std::slice::from_ref).unwrap_or_default(),
        _ => &[],
    }
}

/// @brief 실제 작업이 다른 조건으로 실행됐더라도 현재 선택한 저장값을 비교할 수 있게 남긴다.
pub(super) fn selected_request(settings: &Value) -> String
{
    let steps = shown(&settings["max_timesteps"], "");
    let ratio = shown(&settings["end_criterion"], "");
    format!("선택한 저장 조건 · 단계 상한 {steps} · 종료 에너지 비율 {ratio}")
}

/// @brief 원문에 이미 있는 오류 코드는 중복해 붙이지 않는다.
fn job_error(code: &str, message: &str) -> String
{
    if message.split_whitespace().next() == Some(code)
    {
        return message.to_owned();
    }
    format!("{code} · {message}")
}

/// @brief 선택한 저장 조건의 값이 실제 계산 기록의 실행 단계나 상한을 대신하지 않는다.
fn recorded_values(row: &Value) -> Vec<String>
{
    let reached = match row["state"].as_str()
    {
        Some("end_criterion_reached") => "도달",
        Some("energy_threshold_unmet") => "미도달",
        _ => "미기록",
    };
    let number = |key: &str| row[key].as_u64().map_or_else(|| "미기록".to_owned(), |value| value.to_string());
    let steps = format!("{}단계 · 최대 {}", number("timesteps"), number("max_timesteps"));
    let ratio = row["target_energy_ratio"].as_f64().map_or_else(|| "미기록".to_owned(), |value| format!("{value:.3e}"));
    let elapsed = row["elapsed_seconds"].as_f64().map_or_else(|| "미기록".to_owned(), |value| format!("{value:.2} 초"));
    vec![number("excited_port"), reached.to_owned(), steps, ratio, elapsed]
}

/// @brief 실제 단계, 에너지 기준과 실행 시간은 해당 작업의 종료 기록에 있는 수치만 사용한다.
pub(super) fn termination(detail: &Value) -> Div
{
    let mut pane = div().flex().flex_col().gap_1();
    if let Some(error) = detail["native_termination_error"].as_str()
    {
        let message = if error.starts_with("E_HASH ")
        {
            format!("원본이 달라 종료 수치를 숨겼습니다. 원래 해석 자료를 확인한 뒤 기록을 다시 조회하세요. {error}")
        }
        else
        {
            error.to_owned()
        };
        return pane.child(label("solver-output-actual-error", message).text_color(rgb(0x91251e)));
    }
    if let Some(last) = rows(&detail["events"]).last()
        && let Some(code) = last["error"]["code"].as_str()
    {
        let message = job_error(code, text(&last["error"]["message_ko"]));
        pane = pane.child(label("solver-output-actual-error", message).text_color(rgb(0x91251e)));
    }
    if terminations(detail).is_empty()
    {
        return pane.child(label("solver-output-actual-none", "조회한 작업에 종료 근거가 없습니다.".to_owned()));
    }
    let data = terminations(detail).iter().enumerate().map(|(index, row)|
    {
        (format!("solver-output-actual-{index}"), recorded_values(row))
    }).collect();
    pane.child(table_with_spans("solver-output-actual", "작업별 잔류 에너지 종료 근거",
        &["급전", "기준", "실행 단계와 상한", "목표 비율", "계산 시간"], &[1, 2, 3, 2, 2], data))
        .when(detail["native_termination"]["reused"] == true, |pane|
        {
            pane.child(label("solver-output-reused", "재후처리에 사용한 원래 계산의 기록입니다.".to_owned()))
        })
}

/// @brief 저장 상한을 바꾸고 다시 선택해도 과거의 급전별 종료 단계와 당시 상한을 함께 표시한다.
#[test]
fn selected_limits_do_not_replace_completed_steps_or_original_limit()
{
    let job = json!({"state":"completed", "native_termination":{"runs":[{
        "state":"end_criterion_reached", "excited_port":1, "timesteps":3366, "max_timesteps":12000,
        "target_energy_ratio":1e-3, "elapsed_seconds":19.02
    }]}});
    for (steps, ratio) in [(20000, 1e-4), (10000, 1e-5)]
    {
        let saved = json!({"max_timesteps":steps, "end_criterion":ratio});
        assert!(selected_request(&saved).contains(&format!("단계 상한 {steps} ·")));
        assert_eq!(recorded_values(&terminations(&job)[0]), ["1", "도달", "3366단계 · 최대 12000", "1.000e-3", "19.02 초"]);
    }
}

/// @brief 미지정 조건에는 실행 결과에서 읽은 수치나 기본값을 대신 쓰지 않는다.
#[test]
fn saved_request_keeps_unspecified_fields()
{
    let settings = json!({ "max_timesteps": 20000 });
    assert_eq!(selected_request(&settings), "선택한 저장 조건 · 단계 상한 20000 · 종료 에너지 비율 미정");
}

/// @brief 원문에 코드가 있거나 비슷한 접두어가 있는 실패를 구분한다.
#[test]
fn task_error_reports_each_code_once()
{
    assert_eq!(job_error("E_SOLVER", "E_SOLVER 목표 미도달"), "E_SOLVER 목표 미도달");
    assert_eq!(job_error("E_SOLVER", "목표 미도달"), "E_SOLVER · 목표 미도달");
    assert_eq!(job_error("E_IO", "E_IO_READ"), "E_IO · E_IO_READ");
}

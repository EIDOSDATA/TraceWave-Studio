//! @brief 원래 실행의 게시 자료와 급전별 종료 근거를 읽는다.

use super::super::{Div, Value, div, label, rgb, rows, table_with_spans, text, uuid};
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

/// @brief 실제 단계, 에너지 기준과 실행 시간은 해당 작업의 종료 기록에 있는 수치만 사용한다.
pub(super) fn termination(detail: &Value) -> Div
{
    let mut pane = div().flex().flex_col().gap_1();
    if let Some(error) = detail["native_termination_error"].as_str()
    {
        return pane.child(label("solver-output-actual-error", error.to_owned()).text_color(rgb(0x91251e)));
    }
    if let Some(last) = rows(&detail["events"]).last()
        && let Some(code) = last["error"]["code"].as_str()
    {
        pane = pane.child(label("solver-output-actual-error", format!("{code} · {}", text(&last["error"]["message_ko"]))));
    }
    if terminations(detail).is_empty()
    {
        return pane.child(label("solver-output-actual-none", "조회한 작업에 종료 근거가 없습니다.".to_owned()));
    }
    let data = terminations(detail).iter().enumerate().map(|(index, row)|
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
        (format!("solver-output-actual-{index}"), vec![number("excited_port"), reached.to_owned(), steps, ratio, elapsed])
    }).collect();
    pane.child(table_with_spans("solver-output-actual", "작업별 잔류 에너지 종료 근거",
        &["급전", "기준", "실행 단계와 상한", "목표 비율", "계산 시간"], &[1, 2, 3, 2, 2], data))
        .when(detail["native_termination"]["reused"] == true, |pane|
        {
            pane.child(label("solver-output-reused", "재후처리에 사용한 원래 계산의 기록입니다.".to_owned()))
        })
}

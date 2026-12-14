//! @brief 요약을 접거나 다른 하단 탭에서 작업 중이어도 실제 상태와 상세 진입점을 남긴다.

use super::{ACCENT, Origin, Workspace, control_frame_base, state, text};
use super::super::{reference, selection};
use gpui::{Context, Div, Stateful, prelude::*, px, rgb};
use serde_json::Value;

/// @brief 취소 요청은 종료 전까지 완료로 읽지 않으며 진행률을 임의로 계산하지 않는다.
fn caption(row: &Value) -> String
{
    let title = reference::title(row);
    let stage = state(&row["state"]);
    match row["state"].as_str()
    {
        Some("cancel_requested") => format!("{title} · 취소 요청 · 종료 대기"),
        Some("cancelled") => format!("{title} · 취소 처리 완료"),
        _ if selection::can_cancel(row) => format!("{title} · {stage} · 취소 가능"),
        _ => format!("{title} · {stage}"),
    }
}

/// @brief 첫 작업의 상태에서 상세로 이동하며 실제 취소는 작업표의 별도 단추로만 요청한다.
pub(super) fn current(workspace: &Workspace, row: &Value, cx: &mut Context<Workspace>) -> Stateful<Div>
{
    let id = "job-dock-current";
    let origin = Origin::row(workspace, row, 0);
    let title = caption(row);
    let revision = text(&row["revision"]);
    let description = format!("{title} · 작업 상세 열기 · 작업 {} · 입력 개정 {}",
        text(&row["id"]), revision);
    let button = control_frame_base(origin.key(id), description, 2203).accessibility_id(id)
        .py(px(3.)).border_1().border_color(rgb(0xd5deea)).text_color(rgb(0x215892))
        .when(row["state"] == "cancel_requested", |item| item.bg(rgb(0xfff6e8)).text_color(rgb(0x865000)))
        .hover(|style| style.border_color(rgb(ACCENT)))
        .focus(|style| style.bg(rgb(0xe0edff)).border_color(rgb(ACCENT)).text_color(rgb(0x174a81)))
        .child(format!("{title} · 입력 개정 {revision:.8} · 상세"));
    origin.bind(button, cx)
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 대기에서 실행, 취소 요청과 종료로 이동할 때 실제 취소 가능 여부를 따른다.
    #[test]
    fn shows_real_stage_and_cancellation_availability()
    {
        let mut row = json!({"title":"STEP 발행", "active":true, "can_cancel":true});
        for (stage, name) in [("queued", "대기"), ("preparing", "준비"), ("running", "실행 중"), ("postprocessing", "후처리")]
        {
            row["state"] = json!(stage);
            assert_eq!(caption(&row), format!("STEP 발행 · {name} · 취소 가능"));
        }
        row["can_cancel"] = json!(false);
        assert_eq!(caption(&row), "STEP 발행 · 후처리");
        row["state"] = json!("cancel_requested");
        assert_eq!(caption(&row), "STEP 발행 · 취소 요청 · 종료 대기");
        row["active"] = json!(false);
        for (stage, name) in [("cancelled", "취소 처리 완료"), ("interrupted", "중단"), ("failed", "실패"), ("completed", "완료")]
        {
            row["state"] = json!(stage);
            assert_eq!(caption(&row), format!("STEP 발행 · {name}"));
        }
    }
}

//! @brief 선택한 이벤트와 구분해 같은 작업의 현재 상태와 작업자 종료 기록을 보여준다.

use gpui::{Div, Role, Stateful, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::Result;

use super::{event_pid, label, section_title, state, text};

/// @brief 작업자 번호는 최근 기록부터 찾고 종료 확인은 마지막 이벤트에 명시된 경우에만 표시한다.
fn worker_status(events: &[Value]) -> Option<String>
{
    let pid = events.iter().rev().find_map(event_pid)?;
    if events.last()?["termination_confirmed"] == true
    {
        return Some(format!("작업자 PID {pid} · 프로세스 종료 확인"));
    }
    Some(format!("작업자 PID {pid} · 종료 확인 기록 없음"))
}

/// @brief 이벤트 속성은 현재 상태를 먼저 표시하고, 작업 상세는 기존 본문과 같은 상태를 반복하지 않는다.
pub(super) fn job_authority(prefix: &str, detail: &Value, show_state: bool) -> Stateful<Div>
{
    let events = detail["events"].as_array().map_or(&[][..], Vec::as_slice);
    let latest = events.last().unwrap_or(&Value::Null);
    let source = label(format!("{prefix}-authority-source"), "조회 원본 · 로컬 Rust 작업 기록".to_owned());
    let panel = div().w_full().flex().flex_col().border_1().border_color(rgb(0xd0d8e3))
        .id(format!("{prefix}-authority")).accessibility_id(format!("{prefix}-authority")).role(Role::Group)
        .aria_label("조회 문맥");
    let worker = worker_status(events).map(|message| label(format!("{prefix}-authority-worker"), message));
    if !show_state
    {
        return panel.gap_1().p_2().child(section_title("조회 문맥")).child(source).children(worker);
    }
    panel.px_1().py_1()
        .child(label(format!("{prefix}-authority-state"), format!("현재 작업 상태 {}", state(&detail["state"])))
            .font_weight(gpui::FontWeight::SEMIBOLD).text_color(rgb(0x20344c)))
        .child(label(format!("{prefix}-authority-utc"), format!("현재 상태의 기록 시각 {}", text(&latest["utc"]))))
        .children(worker)
        .child(source)
}

/// @brief 로그에 선택된 과거 이벤트와 별도로 현재 프로젝트의 같은 작업을 조회한다.
pub(super) fn event_authority(result: Result<Value>) -> Div
{
    match result
    {
        Ok(detail) => div().child(job_authority("job-events", &detail, true)),
        Err(error) =>
        {
            let message = error.to_string();
            div().child(div().id("job-events-authority-error").accessibility_id("job-events-authority-error")
                .role(Role::Alert).aria_label(message.clone()).child(message))
        }
    }
}

#[cfg(test)]
mod tests
{
    use super::worker_status;
    use serde_json::json;

    /// @brief 같은 시각에 접수한 취소 요청과 종료 기록은 마지막 사건의 확인 값으로만 구별한다.
    #[test]
    fn worker_confirmation_uses_the_last_event()
    {
        let running = json!({"process_id":5584, "state":"running", "timestamp":1});
        let request = json!({"state":"cancel_requested", "timestamp":1});
        let ended = json!({"state":"cancelled", "timestamp":1, "termination_confirmed":true});
        assert_eq!(worker_status(&[]), None);
        assert_eq!(worker_status(std::slice::from_ref(&ended)), None);
        assert_eq!(worker_status(&[running.clone(), request.clone()]).as_deref(),
            Some("작업자 PID 5584 · 종료 확인 기록 없음"));
        assert_eq!(worker_status(&[running, request, ended]).as_deref(),
            Some("작업자 PID 5584 · 프로세스 종료 확인"));
    }
}

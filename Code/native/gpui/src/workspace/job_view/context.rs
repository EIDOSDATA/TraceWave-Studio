//! @brief 선택한 이벤트와 구분해 같은 작업의 현재 상태와 작업자 종료 기록을 보여준다.

use gpui::{Div, Role, Stateful, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::Project;
use uuid::Uuid;

use super::{event_pid, label, section_title, state, text};

/// @brief 선택한 작업의 최신 상태와 기록된 작업자 종료 근거를 읽는다.
pub(super) fn job_authority(prefix: &str, detail: &Value, show_state: bool) -> Stateful<Div>
{
    let events = detail["events"].as_array().map_or(&[][..], Vec::as_slice);
    let latest = events.last().unwrap_or(&Value::Null);
    let pid = events.iter().rev().find_map(event_pid);
    div().w_full().flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
        .id(format!("{prefix}-authority")).accessibility_id(format!("{prefix}-authority")).role(Role::Group)
        .aria_label("조회 문맥").child(section_title("조회 문맥"))
        .child(label(format!("{prefix}-authority-source"), "조회 원본 · 로컬 Rust 작업 기록".to_owned()))
        .when(show_state, |panel| panel
            .child(label(format!("{prefix}-authority-state"), format!("현재 작업 상태 {}", state(&detail["state"]))))
            .child(label(format!("{prefix}-authority-utc"), format!("현재 상태의 기록 시각 {}", text(&latest["utc"])))))
        .when_some(pid, |panel, pid| {
            let worker = if latest["termination_confirmed"] == true
            {
                format!("작업자 PID {pid} · 프로세스 종료 확인")
            }
            else
            {
                format!("작업자 PID {pid} · 종료 확인 기록 없음")
            };
            panel.child(label(format!("{prefix}-authority-worker"), worker))
        })
}

/// @brief 로그에 선택된 과거 이벤트와 별도로 현재 프로젝트의 같은 작업을 조회한다.
pub(super) fn read_job_authority(project: &Project, id: Uuid) -> Div
{
    match project.desktop_job_detail(id)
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

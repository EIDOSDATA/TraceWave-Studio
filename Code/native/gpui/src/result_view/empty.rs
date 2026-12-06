//! @brief 결과를 고르기 전의 상태와 선택된 원본에서 미기록인 관측을 구분한다.

use gpui::{Context, Div, Role, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::{DesktopSolverAttempt, Project};

use super::{ResultView, Scope, Tab, action_with_focus, array};
use crate::workspace::{Workspace, control, job_state_label, label, section_title};

impl ResultView
{
    /// @brief 원본을 선택하기 전의 첫 목록에서 새 결과 등록을 확인한다.
    pub(crate) fn refresh_unselected_sources(&mut self, project: &Project)
    {
        if self.detail.is_null() && self.page["offset"].as_u64().unwrap_or_default() == 0
            && matches!(self.scope,Scope::Current | Scope::Solver)
        {
            self.read_list(project,0,Value::Null);
        }
    }

    /// @brief 등록되지 않은 결과, 선택 대기와 원본 읽기 실패의 다음 동작을 표시한다.
    pub(super) fn unselected(&self, project: &Project, cx: &mut Context<Workspace>) -> Div
    {
        if self.error.is_some()
        {
            return empty_card("결과 원본을 읽을 수 없습니다.", "오류에 표시된 원본 또는 보존 경로를 확인하십시오.");
        }
        let attempt = match self.scope
        {
            Scope::Current => project.desktop_solver_attempt(Some(project.head())),
            Scope::Solver => project.desktop_solver_attempt(None),
            Scope::Archived {revision,..} => project.desktop_solver_attempt(Some(revision)),
            Scope::Revisions | Scope::Sweep {..} => None,
        };
        let items = array(&self.page["items"]);
        if items.iter().any(|row| row["has_dataset"] == true || row["revision_label"].is_string())
        {
            return empty_card("결과 원본을 선택하십시오.", "선택 목록에서 조회할 개정이나 계산을 여십시오.")
                .when_some(attempt.as_ref().filter(|job| job.active || matches!(job.state.as_str(),"cancelled" | "failed" | "interrupted")),
                    |card, job| card.child(attempt_context(job)).child(attempt_action(job.job,cx)));
        }
        if !items.is_empty()
        {
            return empty_card("복소 자료 미기록", "이 목록에 표시된 원본에는 조회할 복소 자료가 없습니다.");
        }
        let title = match attempt.as_ref()
        {
            Some(job) if job.active => "해석 작업 진행 중",
            Some(job) if job.state == "failed" => "해석 작업 실패",
            Some(job) if job.state == "cancelled" => "해석 작업 취소",
            Some(job) if job.state == "interrupted" => "해석 작업 중단",
            Some(job) if !job.is_run => "아직 조회할 해석 결과가 없습니다",
            Some(_) => "완료 작업의 결과 자료를 확인하십시오",
            None => "아직 조회할 결과가 없습니다",
        };
        empty_card(title,"기존 결과를 열거나 해석 입력을 확인하십시오.")
            .when_some(attempt.as_ref(), |card, job| card.child(attempt_context(job)))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("result-empty-open","기존 결과 열기",35).on_click(action_with_focus(cx, |view,_| {
                    view.tab = Tab::Import;
                    Some(view.import.source_focus())
                })))
                .child(control("result-empty-review","해석 입력 확인",36)
                    .on_click(cx.listener(|workspace, _, window, cx| workspace.open_solver_review(window,cx))))
                .when_some(attempt, |actions, job| actions.child(attempt_action(job.job,cx))))
    }
}

fn empty_card(title: &str, next: &str) -> Div
{
    div().w_full().flex().flex_col().gap_3().p_4().rounded_md().border_1()
        .border_color(rgb(0xc4cfdb)).bg(rgb(0xf8fafc))
        .child(div().id("result-empty-state").accessibility_id("result-empty-state").role(Role::Status)
            .aria_label(title.to_owned()).text_lg().child(title.to_owned()))
        .child(label("result-empty-next",next.to_owned()))
}

fn attempt_context(job: &DesktopSolverAttempt) -> Div
{
    let state = format!("{} · {}",job.title,job_state_label(Some(&job.state)));
    div().flex().flex_col().gap_1()
        .child(section_title(state))
        .child(label("result-empty-job-id",format!("작업 ID {}",job.job)))
        .when_some(job.revision, |rows, id| rows.child(label("result-empty-job-revision",format!("입력 개정 {id}"))))
        .when_some(job.error_code.as_ref(), |rows, code| rows.child(label("result-empty-job-error",format!("오류 코드 {code}"))))
}

fn attempt_action(id: uuid::Uuid, cx: &mut Context<Workspace>) -> impl IntoElement
{
    control("result-empty-job","해석 작업 보기",37)
        .on_click(cx.listener(move |workspace, _, window, cx| workspace.open_solver_job(id,window,cx)))
}

/// @brief 선택한 봉인 결과에서 없는 관측을 명시하고 차트를 생략한다.
pub(super) fn recording_status(id: &'static str, title: &'static str) -> impl IntoElement
{
    div().id(id).accessibility_id(id).role(Role::Status).aria_label(title)
        .flex().flex_col().gap_1().child(title)
        .child(label(format!("{id}-source"), "선택한 결과의 기록 설정과 원본 개정을 확인하십시오.".to_owned()))
}

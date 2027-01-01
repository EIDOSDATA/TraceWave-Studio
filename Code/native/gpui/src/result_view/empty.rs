//! @brief 결과 원본을 고르기 전의 상태와 선택한 원본의 미기록 관측을 구분한다.

mod actions;
mod controls;
mod publication;
#[cfg(test)]
mod tests;

use super::{ResultView, Scope, Tab, array};
use crate::workspace::{FocusTarget, Workspace, job_state_label, label, section_title};
use gpui::{Context, Div, FontWeight, Role, Window, div, prelude::*, px, rgb};
use publication::Publication;
use uuid::Uuid;
use serde_json::Value;
use tracewave_core::{DesktopSolverAttempt, Project};

/// @brief 작업이 끝나도 사용자가 읽던 단추와 봉인한 원본을 구분해서 유지한다.
pub(super) struct EmptyView
{
    generation: Uuid,
    open: FocusTarget,
    review: FocusTarget,
    job: FocusTarget,
    published: FocusTarget,
    choose: FocusTarget,
    publication: Option<Publication>,
}

impl EmptyView
{
    /// @brief 완료 알림이 나타나기 전후에 같은 작업 단추의 초점과 순서를 재사용한다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            generation: Uuid::new_v4(),
            open: FocusTarget::new(35, window, cx),
            review: FocusTarget::new(36, window, cx),
            job: FocusTarget::new(37, window, cx),
            published: FocusTarget::new(38, window, cx),
            choose: FocusTarget::new(39, window, cx),
            publication: None,
        }
    }
}

/// @brief 서로 다른 범위에 속한 작업을 현재 개정의 해석으로 표시하지 않는다.
pub(super) fn attempt(project: &Project, scope: Scope) -> Option<DesktopSolverAttempt>
{
    match scope
    {
        Scope::Current => project.desktop_solver_attempt(Some(project.head())),
        Scope::Solver => project.desktop_solver_attempt(None),
        Scope::Archived { revision, .. } => project.desktop_solver_attempt(Some(revision)),
        Scope::Revisions | Scope::Sweep { .. } => None,
    }
}

/// @brief 진행·실패·취소와 성공 게시를 기존 자료의 유무보다 먼저 알린다.
fn message(
    job: Option<&DesktopSolverAttempt>, published: bool, selectable: bool, listed: bool,
) -> (&'static str, &'static str)
{
    match job
    {
        Some(job) if job.active =>
            ("해석 작업 진행 중", "새 결과는 해석이 끝나고 자료가 등록되면 열 수 있습니다."),
        Some(job) if job.state == "failed" =>
            ("해석 작업 실패", "작업 기록에서 실패 원인을 확인하십시오. 이 작업의 결과는 게시되지 않았습니다."),
        Some(job) if job.state == "cancelled" =>
            ("해석 작업 취소", "취소한 작업의 결과는 게시되지 않았습니다."),
        Some(job) if job.state == "interrupted" =>
            ("해석 작업 중단", "작업 기록에서 중단된 시점과 입력 개정을 확인하십시오."),
        Some(job) if published && job.is_run && job.state == "completed" =>
            ("해석 결과가 등록되었습니다", "완료한 해석의 네트워크 결과를 열거나 다른 원본을 선택하십시오."),
        _ if selectable =>
            ("결과 원본을 선택하십시오.", "선택 목록에서 조회할 개정이나 계산을 여십시오."),
        _ if listed =>
            ("복소 자료 미기록", "이 목록에 표시된 원본에는 조회할 복소 자료가 없습니다."),
        Some(job) if !job.is_run =>
            ("아직 조회할 해석 결과가 없습니다", "해석 입력과 준비 상태를 확인하십시오."),
        Some(_) =>
            ("완료 작업의 결과 자료를 확인하십시오", "작업의 입력 개정과 결과 목록의 범위를 확인하십시오."),
        None =>
            ("아직 조회할 결과가 없습니다", "기존 결과 파일을 가져오거나 해석 입력을 확인하세요."),
    }
}

impl ResultView
{
    /// @brief 새 완료 결과는 목록에만 반영하고 선택한 원본, 표시량과 고정 표본은 바꾸지 않는다.
    pub(crate) fn refresh_unselected_sources(&mut self, project: &Project)
    {
        if !matches!(self.scope, Scope::Current | Scope::Solver)
        {
            self.empty.renew_controls();
            return;
        }
        let offset = self.page["offset"].as_u64().unwrap_or_default() as usize;
        let previous_error = self.error.take();
        let previous_hash = self.page["catalog_hash"].clone();
        self.read_list(project, 0, Value::Null);
        if self.error.is_none() && offset > 0 && self.page["total"].as_u64().is_some_and(|total| offset < total as usize)
        {
            self.read_list(project, offset, self.page["catalog_hash"].clone());
        }
        if self.error.is_none() && (self.detail.is_object() || self.page["catalog_hash"] == previous_hash)
        {
            self.error = previous_error;
        }
    }

    /// @brief 사용자가 아직 열지 않은 결과를 차트나 수치의 출처로 표시하지 않는다.
    pub(super) fn empty_properties(&self) -> Div
    {
        let source = match self.scope
        {
            Scope::Current => "현재 개정",
            Scope::Revisions => "보존 개정",
            Scope::Solver => "완료 해석",
            Scope::Archived { .. } => "보존 개정의 자료",
            Scope::Sweep { .. } => "설계 스윕",
        };
        div().flex().flex_col().p_3().gap_3()
            .child(section_title("결과 선택").font_weight(FontWeight::SEMIBOLD))
            .child(label("result-empty-scope", format!("목록 범위 · {source}")))
            .child(label("results-properties-empty", "선택 결과 · 없음".to_owned()))
            .child(label("result-empty-chart", "그래프 · 자료 연결 전 표시하지 않음".to_owned()))
    }

    /// @brief 목록의 등록 항목과 선택한 작업의 실제 완료 여부를 독립적으로 표시한다.
    pub(super) fn unselected(&self, project: &Project, compact: bool, cx: &mut Context<Workspace>) -> Div
    {
        let job = attempt(project, self.scope);
        let origin = job.as_ref().and_then(|job| self.origins.latest(job.job));
        let publication = self.empty.publication.filter(|record|
        {
            !matches!(origin, Some(Err(_))) && job.as_ref().is_some_and(|job| record.matches(job))
        });
        let items = array(&self.page["items"]);
        let selectable = items.iter().any(|row| row["has_dataset"] == true || row["revision_label"].is_string());
        let (title, next) = if self.error.is_some()
        {
            ("결과 원본을 읽을 수 없습니다.".to_owned(), "오류에 표시된 원본 또는 보존 경로를 확인하십시오.")
        }
        else if let Some(Err(_)) = origin
        {
            ("해석 출처 확인 불가".to_owned(), "해석 계획과 원문이 함께 있는 보존 사본에서 확인하세요.")
        }
        else if let (Some(Ok(item)), Some(job)) = (origin, job.as_ref())
        {
            super::rf::message(item, job, publication.is_some())
        }
        else
        {
            let (title, next) = message(job.as_ref(), publication.is_some(), selectable, !items.is_empty());
            (title.to_owned(), next)
        };
        let center = div().w_full().flex_grow(1.).flex().flex_col().items_center()
            .when(!compact, |panel| panel.gap_3().justify_center().min_h(px(230.)).py_3())
            .when(compact, |panel| panel.py_1().gap_1())
            .child(div().id("result-empty-state").accessibility_id("result-empty-state")
                .role(Role::Status).aria_label(title.clone()).font_weight(FontWeight::SEMIBOLD)
                .text_lg().text_color(rgb(0x20344c)).child(title))
            .child(label("result-empty-next", next.to_owned()))
            .when_some(self.error.as_ref(), |card, error|
            {
                card.child(super::workbench::error_notice(error).max_w_full().when(compact, |notice| notice.py_1()))
            })
            .when_some(origin.filter(|_| self.error.is_none()), |card, origin| match origin
            {
                Ok(item) => card.child(super::rf::attempt_card(item)),
                Err(error) => card.child(label("result-empty-origin-error", error.clone()).text_color(rgb(0x91251e))),
            })
            .when_some(job.as_ref(), |card, job| card.child(attempt_context(job)))
            .child(self.empty.actions(job.as_ref(), publication, selectable, !self.has_edit_draft(), cx));
        div().w_full().min_w_0().flex_grow(1.).flex().flex_col().gap_3().child(center)
            .child(label("result-empty-recordings",
                "기록하지 않은 방사·필드·전력 자료는 해당 결과에서 조회할 수 없습니다.".to_owned())
                .flex_none().p_2().rounded(px(3.)).border_1().border_color(rgb(0xc7ddfb))
                .bg(rgb(0xeaf3ff)).text_color(rgb(0x1157b3)))
    }
}

/// @brief 목록에 과거 해석이 있더라도 표시한 상태가 어느 작업과 입력에 속하는지 밝힌다.
fn attempt_context(job: &DesktopSolverAttempt) -> Div
{
    let state = format!("{} · {}", job.title, job_state_label(Some(&job.state)));
    div().min_w_0().max_w_full().flex().flex_col().gap_1().px_3().py_2()
        .bg(rgb(0xf4f7fb)).rounded(px(3.))
        .child(label("result-empty-job-state", state).font_weight(FontWeight::SEMIBOLD))
        .child(label("result-empty-job-id", format!("작업 ID {}", job.job)))
        .when_some(job.revision, |rows, id| rows.child(label("result-empty-job-revision", format!("입력 개정 {id}"))))
        .when_some(job.error_code.as_ref(), |rows, code|
        {
            rows.child(label("result-empty-job-error", format!("오류 코드 {code}")).text_color(rgb(0x91251e)))
        })
}

/// @brief 선택한 봉인 결과에서 없는 관측을 명시하고 차트를 생략한다.
pub(super) fn recording_status(id: &'static str, title: &'static str) -> impl IntoElement
{
    div().id(id).accessibility_id(id).role(Role::Status).aria_label(title)
        .flex().flex_col().gap_1().child(title)
        .child(label(format!("{id}-source"), "선택한 결과의 기록 설정과 원본 개정을 확인하십시오.".to_owned()))
}

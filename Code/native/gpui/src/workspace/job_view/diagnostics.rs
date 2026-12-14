//! @brief 선택 이벤트와 연결된 허용 필드만 담은 진단을 검토하고 그대로 저장한다.

mod source;
#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::Arc;

use gpui::{Context, Div, FocusHandle, Role, Window, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::{PreparedJobDiagnostics, Project};
use uuid::Uuid;

use super::{FocusTarget, Workspace, control, events::action, identity, label, section_title, state, text};

/// @brief 검토한 원본 문자열은 요약이나 저장을 위해 다시 직렬화하지 않는다.
pub(super) struct Review
{
    pub(super) owner: Uuid,
    bundle: Arc<PreparedJobDiagnostics>,
    job: Value,
    selected: Value,
    current: String,
    focus: FocusHandle,
    body: FocusTarget,
    pending: Option<Uuid>,
    notice: Option<(String, bool)>,
}

impl Review
{
    /// @brief 진단을 구성한 시점의 입력과 이벤트 및 현재 편집 개정을 분리한다.
    pub(super) fn render(&self, project: &Project, source: Option<Div>, cx: &mut Context<Workspace>) -> (Div, Option<Div>)
    {
        let body = div().w_full().min_w_0().flex().flex_col().gap_2().text_sm()
            .child(section_title("진단 묶음 검토"))
            .child(div().flex().flex_wrap().gap_2()
                .child(action(control("job-diagnostics-back", "이벤트로 돌아가기", 28).track_focus(&self.focus),
                    self.owner, cx, |workspace, window, cx| workspace.close_job_diagnostics(window, cx)))
                .when(self.pending.is_none(), |row| row.child(action(
                    control("job-diagnostics-save", "이 진단을 JSON 파일로 저장", 29), self.owner, cx,
                    |workspace, window, cx| workspace.save_job_diagnostics(window, cx)))))
            .when_some(self.notice.as_ref(), |view, (message, failed)|
            {
                let role = if *failed
                {
                    Role::Alert
                }
                else
                {
                    Role::Status
                };
                view.child(div().id("job-diagnostics-status").accessibility_id("job-diagnostics-status")
                    .role(role).aria_label(message.clone()).child(message.clone()))
            })
            .child(label("job-diagnostics-name", self.bundle.file_name().to_owned()))
            .child(label("job-diagnostics-scope",
                "선택 작업 전체의 상태와 식별자를 포함합니다. 로그·취소 사유·오류 메시지 원문은 포함하지 않습니다.".to_owned()))
            .child(self.body.track_section(div().id("job-diagnostics-preview").accessibility_id("job-diagnostics-preview")
                .role(Role::Group).aria_label("저장할 진단 JSON 전체").min_w_0().p_2()
                .border_1().border_color(rgb(0xd5deea)).bg(rgb(0xf8fafc))
                .focus(|style| style.border_color(rgb(0x1464ce)))
                .child(label("job-diagnostics-content", self.bundle.content().to_owned()).font_family("Consolas"))));
        let job = &self.job;
        let panel = div().min_w_0().flex().flex_col().gap_2().p_2()
            .child(section_title("진단의 출처").text_sm().p_2().bg(rgb(0xf4f7fb)))
            .children(source)
            .child(label("job-diagnostics-job", format!("작업 {}", text(&job["job_id"]))))
            .child(label("job-diagnostics-run", format!("실행 {}", text(&job["run_id"]))))
            .child(label("job-diagnostics-input", format!("실행 입력 개정 {}", text(&job["input_revision"]))))
            .child(label("job-diagnostics-review", format!("검토 시 편집 개정 {}", self.current)))
            .child(label("job-diagnostics-current", format!("현재 편집 개정 {}", project.head())))
            .child(label("job-diagnostics-selected", format!("선택 이벤트 {} · {}",
                self.selected["seq"], state(&self.selected["state"]))))
            .child(label("job-diagnostics-state", format!("검토 시 작업 상태 {} · 이벤트 {}건",
                state(&job["state"]), job["event_count"])))
            .child(label("job-diagnostics-length", format!("UTF-8 JSON {}바이트", self.bundle.content().len())));
        (body, Some(panel))
    }
}

impl Workspace
{
    /// @brief 목록에서 선택한 작업·실행·개정과 맞는 영속 이벤트를 확인한 뒤에만 검토를 연다.
    pub(super) fn open_job_diagnostics(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(events) = self.jobs.as_mut().and_then(|jobs| jobs.events.as_mut()) else
        {
            return;
        };
        let Some(selected) = events.selected_event().filter(|row| identity(&row["job_id"]) == Some(id)).cloned() else
        {
            return;
        };
        events.refresh_source(&self.project);
        let result = self.project.prepare_desktop_job_diagnostics(id).and_then(|bundle|
        {
            let job = source::checked_job(bundle.content(), &selected, self.project.id(), self.project.head())?;
            Ok((bundle, job))
        });
        match result
        {
            Ok((bundle, job)) =>
            {
                let focus = cx.focus_handle().tab_index(28).tab_stop(true);
                focus.focus(window, cx);
                events.diagnostic = Some(Review
                {
                    owner: Uuid::new_v4(),
                    bundle: Arc::new(bundle),
                    job,
                    selected,
                    current: self.project.head().to_string(),
                    focus,
                    body: FocusTarget::new(30, window, cx),
                    pending: None,
                    notice: None,
                });
                self.error = None;
                self.scroll.set_offset(Default::default());
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 기존 검색 결과에 돌아가며 원래 작업 선택을 보존한다.
    fn close_job_diagnostics(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(events) = self.jobs.as_mut().and_then(|jobs| jobs.events.as_mut())
        {
            if events.diagnostic.as_ref().is_some_and(|review| review.pending.is_some())
            {
                return;
            }
            events.diagnostic = None;
            events.refresh_source(&self.project);
            events.focus_query(window, cx);
            self.error = None;
            self.scroll.set_offset(Default::default());
            cx.notify();
        }
    }

    /// @brief 사용자가 경로를 고른 경우에만 검토한 바이트를 프로젝트 밖에 게시한다.
    fn save_job_diagnostics(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(review) = self.active_job_diagnostics() else
        {
            return;
        };
        if review.pending.is_some()
        {
            return;
        }
        let request = Uuid::new_v4();
        review.owner = Uuid::new_v4();
        review.pending = Some(request);
        review.notice = Some(("진단을 저장할 경로를 선택하십시오.".to_owned(), false));
        let bundle = review.bundle.clone();
        review.focus.focus(window, cx);
        let chooser = cx.prompt_for_new_path(Path::new(""), Some(bundle.file_name()));
        cx.spawn(async move |entity, cx|
        {
            let target = chooser.await;
            let matching = entity.update(cx, |workspace, _|
            {
                workspace.active_job_diagnostics().is_some_and(|review| review.pending == Some(request))
            }).unwrap_or(false);
            if !matching
            {
                return;
            }
            let status = match target
            {
                Ok(Ok(Some(path))) => cx.background_executor().spawn(async move
                {
                    match bundle.save_to(&path)
                    {
                        Ok(()) => (format!("진단을 저장했습니다. {}", path.display()), false),
                        Err(error) => (error.to_string(), true),
                    }
                }).await,
                Ok(Err(error)) => (format!("저장 경로를 열 수 없습니다. {error}"), true),
                _ => ("진단 내보내기를 취소했습니다.".to_owned(), false),
            };
            let _ = entity.update(cx, |workspace, cx|
            {
                if let Some(review) = workspace.active_job_diagnostics().filter(|review| review.pending == Some(request))
                {
                    review.owner = Uuid::new_v4();
                    review.pending = None;
                    review.notice = Some(status);
                    cx.notify();
                }
            });
        }).detach();
        cx.notify();
    }

    /// @brief 다른 검토로 넘어간 경우 이전 저장 결과를 새 화면에 기록하지 않는다.
    fn active_job_diagnostics(&mut self) -> Option<&mut Review>
    {
        if self.pane != super::Pane::Jobs || self.has_input_review()
        {
            return None;
        }
        let jobs = self.jobs.as_mut().filter(|jobs| jobs.log.is_none())?;
        jobs.events.as_mut()?.diagnostic.as_mut()
    }
}

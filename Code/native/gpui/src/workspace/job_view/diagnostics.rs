//! @brief 선택 작업에서 진단 본문을 검토하고 명시적으로 외부 파일에 저장한다.

use std::path::Path;
use std::sync::Arc;

use gpui::{Context, Div, FocusHandle, Role, Window, div, prelude::*, rgb};
use tracewave_core::PreparedJobDiagnostics;
use uuid::Uuid;

use super::{Workspace, control, label, section_title};

pub(super) struct Review
{
    bundle: Arc<PreparedJobDiagnostics>,
    focus: FocusHandle,
    pending: Option<Uuid>,
    notice: Option<(String, bool)>,
}

impl Review
{
    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        div().w_full().flex().flex_col().gap_2()
            .child(section_title("진단 묶음 검토"))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("job-diagnostics-back", "이벤트로 돌아가기", 28).track_focus(&self.focus)
                    .on_click(cx.listener(|workspace, _, window, cx| workspace.close_job_diagnostics(window, cx))))
                .when(self.pending.is_none(), |row| row.child(
                    control("job-diagnostics-save", "이 진단을 JSON 파일로 저장", 29)
                        .on_click(cx.listener(|workspace, _, window, cx| workspace.save_job_diagnostics(window, cx))))))
            .when_some(self.notice.as_ref(), |view, (message, failed)| view.child(div().id("job-diagnostics-status")
                .accessibility_id("job-diagnostics-status").role(if *failed { Role::Alert } else { Role::Status })
                .aria_label(message.clone()).child(message.clone())))
            .child(label("job-diagnostics-name", self.bundle.file_name().to_owned()))
            .child(label("job-diagnostics-content", self.bundle.content().to_owned()).font_family("Consolas")
                .border_1().border_color(rgb(0xd0d8e3)).bg(rgb(0xf8fafc)).p_3())
    }
}

impl Workspace
{
    /// @brief 선택한 실제 작업의 진단을 고정해 저장 전에 전체 본문을 표시한다.
    pub(super) fn open_job_diagnostics(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(events) = self.jobs.as_mut().and_then(|jobs| jobs.events.as_mut()) else
        {
            return;
        };
        match self.project.prepare_desktop_job_diagnostics(id)
        {
            Ok(bundle) =>
            {
                let focus = cx.focus_handle().tab_index(28).tab_stop(true);
                focus.focus(window, cx);
                events.diagnostic = Some(Review { bundle: Arc::new(bundle), focus, pending: None, notice: None });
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
            events.diagnostic = None;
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
        review.pending = Some(request);
        review.notice = Some(("진단을 저장할 경로를 선택하십시오.".to_owned(), false));
        let bundle = review.bundle.clone();
        review.focus.focus(window, cx);
        let chooser = cx.prompt_for_new_path(Path::new(""), Some(bundle.file_name()));
        cx.spawn(async move |entity, cx| {
            let target = chooser.await;
            let matching = entity.update(cx, |workspace, _| {
                workspace.active_job_diagnostics().is_some_and(|review| review.pending == Some(request))
            }).unwrap_or(false);
            if !matching
            {
                return;
            }
            let status = match target
            {
                Ok(Ok(Some(path))) => cx.background_executor().spawn(async move {
                    match bundle.save_to(&path)
                    {
                        Ok(()) => (format!("진단을 저장했습니다. {}", path.display()), false),
                        Err(error) => (error.to_string(), true),
                    }
                }).await,
                Ok(Err(error)) => (format!("저장 경로를 열 수 없습니다. {error}"), true),
                _ => ("진단 내보내기를 취소했습니다.".to_owned(), false),
            };
            let _ = entity.update(cx, |workspace, cx| {
                if let Some(review) = workspace.active_job_diagnostics().filter(|review| review.pending == Some(request))
                {
                    review.pending = None;
                    review.notice = Some(status);
                    cx.notify();
                }
            });
        }).detach();
        cx.notify();
    }

    fn active_job_diagnostics(&mut self) -> Option<&mut Review>
    {
        self.jobs.as_mut()?.events.as_mut()?.diagnostic.as_mut()
    }
}

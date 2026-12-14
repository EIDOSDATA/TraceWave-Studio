//! @brief 채택한 작업 사본의 수명과 원본 비교 화면의 복귀 위치를 함께 보관한다.

use super::{Context, FocusHandle, Result, ResultView, TargetDeparture, Window, Workspace, control};
use super::focus_reveal::FocusTarget;
use gpui::{Div, prelude::*};
use tracewave_core::Error;

/// @brief 사본을 연 순서대로 원래 프로젝트와 진입 단추를 복원한다.
pub(super) struct Original
{
    workspace: Box<Workspace>,
    origin: Option<FocusHandle>,
    return_button: FocusTarget,
}

impl Original
{
    /// @brief 현재 편집 대상과 저장 후 전환할 프로젝트를 따로 표시한다.
    pub(super) fn route(&self, copy: &str) -> String
    {
        format!("작업 사본 · {copy}   →   원래 프로젝트 · {}", self.workspace.title)
    }

    /// @brief 저장하지 않고 사본에 머무르면 복귀를 다시 요청할 수 있게 한다.
    pub(super) fn return_focus(&self) -> FocusHandle
    {
        self.return_button.handle()
    }

    /// @brief 작업대 안에서 원본 복귀 단추가 다시 보일 때까지 스크롤한다.
    pub(super) fn button(&self, cx: &mut Context<Workspace>) -> Div
    {
        let button = control("return-original-project", "원래 프로젝트로 돌아가기", 20)
            .on_click(cx.listener(|view, _, window, cx|
            {
                if !view.request_target_departure(TargetDeparture::OriginalProject, window, cx)
                    && !view.block_editor_exit(true, window, cx)
                {
                    view.return_to_original(window, cx);
                }
            }));
        self.return_button.track(button)
    }
}

impl Workspace
{
    /// @brief 사본을 열고 ID와 접수를 확인한 뒤에만 원본에서 선택한 채택 위치를 넘겨받는다.
    pub(crate) fn open_adopted_sweep_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<()>
    {
        if self.project.desktop_active_solver_run().is_some() || self.project.desktop_active_grid_study().is_some()
        {
            return Err(Error::Conflict("openEMS 작업이 종료된 뒤 다른 프로젝트를 열 수 있습니다."));
        }
        if self.project.has_active_desktop_output()? || self.project.has_active_desktop_pcb_import()
        {
            return Err(Error::Conflict("PCB 원문 읽기와 출력이 종료된 뒤 다른 프로젝트를 열 수 있습니다."));
        }
        let (path, expected) = self.project.sweep_selection_copy_location()?;
        let next = Self::open(&path, None)?;
        if next.project.id() != expected
        {
            return Err(Error::Integrity("열린 프로젝트의 ID가 접수한 채택 사본과 다릅니다."));
        }
        self.project.acknowledge_sweep_selection()?;
        let origin = self.results.as_deref_mut().map(ResultView::clear_sweep_adoption);
        let original = std::mem::replace(self, next);
        self.previous = Some(Original
        {
            workspace: Box::new(original),
            origin,
            return_button: FocusTarget::new(20, window, cx),
        });
        self.resume_solver_execution(cx);
        self.scroll.set_offset(Default::default());
        self.focus_opened(window, cx);
        cx.notify();
        Ok(())
    }

    /// @brief 연구 초안을 닫는 등 다른 경로에서 복귀해도 사본의 미저장 개정을 남겨 두지 않는다.
    pub(super) fn return_to_original(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.project.desktop_active_solver_run().is_some() || self.project.desktop_active_grid_study().is_some()
        {
            self.error = Some("openEMS 작업이 종료된 뒤 원래 프로젝트로 돌아갈 수 있습니다.".to_owned());
        }
        else if self.project.has_active_desktop_output().unwrap_or(true) || self.project.has_active_desktop_pcb_import()
        {
            self.error = Some("PCB 원문 읽기와 출력이 종료된 뒤 원래 프로젝트로 돌아갈 수 있습니다.".to_owned());
        }
        else if self.results.as_deref().is_some_and(ResultView::has_edit_draft)
        {
            self.error = Some("열린 편집 초안을 먼저 적용하거나 닫으십시오.".to_owned());
        }
        else if self.project.head() != self.project.saved_revision()
        {
            self.request_target_departure(TargetDeparture::OriginalProject, window, cx);
        }
        else if let Some(previous) = self.previous.take()
        {
            *self = *previous.workspace;
            if let Some(focus) = previous.origin
            {
                focus.focus(window, cx);
            }
            else
            {
                self.focus_opened(window, cx);
            }
        }
        cx.notify();
    }
}

//! @brief 급전 편집에서 확인한 입력을 같은 포트의 기존 적용 경로로 전달한다.

use super::{Context, PortView, Window, Workspace};
use crate::workspace::{TargetDeparture, input_review::{DesignDraft, Editor}};

impl PortView
{
    /// @brief 실제 변경을 확인할 수 있는 급전 편집기만 명령 찾기에서 작업 전환을 허용한다.
    pub(in crate::workspace) fn supports_input_review(&self) -> bool
    {
        self.draft.is_some() || self.excitation_draft.is_some() || self.terminal_draft.is_some()
            || self.region_draft.is_some()
    }

    /// @brief 확인창이 열리면 원래 급전 입력을 유지하고 이전 화면의 조작만 만료한다.
    pub(in crate::workspace) fn renew_port_controls(&mut self)
    {
        if let Some(draft) = &mut self.draft
        {
            draft.renew_controls();
        }
        if let Some(draft) = &mut self.region_draft
        {
            draft.renew_controls();
        }
        if let Some(draft) = &mut self.excitation_draft
        {
            draft.renew_controls();
        }
        if let Some(draft) = &mut self.terminal_draft
        {
            draft.renew_controls();
        }
    }

    /// @brief 현재 열린 편집기의 급전 조건, 영역, 단자 또는 여기 방향과 극성을 비교한다.
    pub(in crate::workspace) fn review_input(&self, cx: &Context<Workspace>) -> Option<DesignDraft>
    {
        if let Some(draft) = &self.region_draft
        {
            return draft.review_input(cx);
        }
        if let Some(draft) = &self.terminal_draft
        {
            return draft.review_input(cx);
        }
        if let Some(draft) = &self.excitation_draft
        {
            return draft.review_input(cx);
        }
        self.draft.as_ref()?.review_input(cx)
    }
}

impl Workspace
{
    /// @brief 취소 단추와 Esc로 변경한 조건을 즉시 버리지 않는다.
    pub(in crate::workspace) fn cancel_port_editor(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.port_view.as_ref().is_some_and(PortView::supports_input_review)
            && self.request_target_departure(TargetDeparture::Dismiss, window, cx)
        {
            return;
        }
        self.discard_port_editor(window, cx);
    }

    /// @brief 거절된 입력과 진단을 유지하고 성공한 경우에만 이동을 허용한다.
    pub(in crate::workspace) fn apply_reviewed_port(&mut self, editor: Editor, window: &mut Window, cx: &mut Context<Self>)
        -> Result<(), String>
    {
        match editor
        {
            Editor::PortRegion => self.apply_port_region_draft(window, cx),
            Editor::PortTerminals => self.apply_port_terminal_draft(window, cx),
            Editor::PortExcitation => self.apply_port_excitation_draft(window, cx),
            Editor::PortConditions => self.apply_port_draft(window, cx),
            _ => return Err("급전 편집기를 다시 확인하십시오.".to_owned()),
        }
        if let Some(view) = &self.port_view && view.supports_input_review()
        {
            return Err(view.error.clone().unwrap_or_else(|| "급전 조건의 입력을 확인하십시오.".to_owned()));
        }
        Ok(())
    }
}

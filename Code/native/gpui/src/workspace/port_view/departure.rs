//! @brief 급전 편집에서 확인한 입력을 같은 포트의 기존 적용 경로로 전달한다.

use super::{Context, PortView, Window, Workspace};
use crate::workspace::{TargetDeparture, input_review::DesignDraft};

impl PortView
{
    /// @brief 명령 찾기에서 이탈 확인을 지원하는 조건 편집만 구별한다.
    pub(in crate::workspace) fn editing_conditions(&self) -> bool
    {
        self.draft.is_some()
    }

    /// @brief 직접 입력한 저항·대역·기준면의 변경을 함께 비교한다.
    pub(in crate::workspace) fn review_input(&self, cx: &Context<Workspace>) -> Option<DesignDraft>
    {
        self.draft.as_ref()?.review_input(cx)
    }
}

impl Workspace
{
    /// @brief 취소 단추와 Esc로 변경한 조건을 즉시 버리지 않는다.
    pub(in crate::workspace) fn cancel_port_editor(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.port_view.as_ref().is_some_and(PortView::editing_conditions)
            && self.request_target_departure(TargetDeparture::Dismiss, window, cx)
        {
            return;
        }
        self.discard_port_editor(window, cx);
    }

    /// @brief 거절된 입력과 진단을 유지하고 성공한 경우에만 이동을 허용한다.
    pub(in crate::workspace) fn apply_reviewed_port(&mut self, window: &mut Window, cx: &mut Context<Self>)
        -> Result<(), String>
    {
        self.apply_port_draft(window, cx);
        if let Some(view) = &self.port_view && view.editing_conditions()
        {
            return Err(view.error.clone().unwrap_or_else(|| "급전 조건의 입력을 확인하십시오.".to_owned()));
        }
        Ok(())
    }
}

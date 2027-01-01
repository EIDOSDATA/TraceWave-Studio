//! @brief 적용 전 기판과 후보 검토에서 닫기를 취소하면 마지막 명령으로 돌아간다.

use super::Workspace;
use gpui::{Context, FocusHandle, ScrollHandle, Window};

pub(in crate::workspace::literature) struct Controls
{
    pub(super) compare: FocusHandle,
    pub(super) edit: FocusHandle,
    pub(super) close: FocusHandle,
    pub(super) apply: FocusHandle,
    pub(in crate::workspace::literature) scroll: ScrollHandle,
    previous: Option<FocusHandle>,
}

impl Controls
{
    /// @brief 미리보기와 다시 미리보기는 기존 입력 단계의 공통 초점을 이어 쓴다.
    pub(in crate::workspace::literature) fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            compare: cx.focus_handle().tab_index(150).tab_stop(true),
            edit: cx.focus_handle().tab_index(158).tab_stop(true),
            close: cx.focus_handle().tab_index(159).tab_stop(true),
            apply: cx.focus_handle().tab_index(161).tab_stop(true),
            scroll: ScrollHandle::new(),
            previous: None,
        }
    }

    /// @brief 이번 검토에 속한 단추만 복귀 대상으로 인정한다.
    pub(in crate::workspace::literature) fn remember(&mut self, window: &Window)
    {
        self.previous = [&self.compare, &self.edit, &self.close, &self.apply]
            .into_iter().find(|focus| focus.is_focused(window)).cloned();
    }

    /// @brief 닫기 요청 한 건에 연결된 초점은 계속 편집을 선택할 때 한 번만 사용한다.
    pub(in crate::workspace::literature) fn restore(&mut self) -> Option<FocusHandle>
    {
        self.previous.take()
    }
}

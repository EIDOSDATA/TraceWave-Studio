//! @brief 본창 종료와 진단 창 닫기에서 작업자 경로 초안과 진행 중인 검사를 보호한다.

use super::{Context, EnvironmentView, Window};
use gpui::{App, KeyDownEvent};

/// @brief 본창의 닫기 요청과 편집 확인 후의 직접 종료 모두에서 작업자를 중단하기 전에 확인한다.
pub(crate) fn allow_main_close(cx: &mut App) -> bool
{
    for handle in cx.windows().into_iter().filter_map(|handle| handle.downcast::<EnvironmentView>())
    {
        let allowed = handle.update(cx, |view, window, cx|
        {
            if view.request_environment_close(window, cx)
            {
                return true;
            }
            if !view.runtime.choosing() && !view.diagnosis.saving && cx.active_window() != Some(window.window_handle())
            {
                window.activate_window();
            }
            false
        });
        if !matches!(allowed, Ok(true))
        {
            return false;
        }
    }
    true
}

#[derive(Debug, PartialEq, Eq)]
enum Decision
{
    Wait,
    Review,
    Cancel,
    Close,
}

/// @brief 후보를 버리는 동작은 해당 탭에서 사용자가 Esc를 새로 누른 경우에만 허용한다.
fn decision(ready: bool, dirty: bool, cancel: bool) -> Decision
{
    if !ready
    {
        Decision::Wait
    }
    else if !dirty
    {
        Decision::Close
    }
    else if cancel
    {
        Decision::Cancel
    }
    else
    {
        Decision::Review
    }
}

impl EnvironmentView
{
    /// @brief 창 닫기는 현재 초안을 폐기하지 않고 저장과 취소가 있는 탭으로 복귀한다.
    pub(crate) fn request_environment_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        self.resolve_close(false, window, cx)
    }

    /// @brief 길게 누른 키가 후보 복귀와 취소, 창 닫기를 연이어 실행하지 않게 한다.
    pub(super) fn escape(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if !event.is_held && !event.keystroke.modifiers.modified() && self.resolve_close(self.candidate(), window, cx)
        {
            window.remove_window();
        }
    }

    /// @brief 파일 선택·검사·내보내기가 끝날 때까지 현재 탭과 초점을 유지한다.
    fn resolve_close(&mut self, cancel: bool, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        match decision(self.can_close(), self.runtime.dirty(), cancel)
        {
            Decision::Wait => false,
            Decision::Close => true,
            Decision::Review =>
            {
                self.runtime.remind_before_close();
                self.show_paths(window, cx);
                false
            }
            Decision::Cancel =>
            {
                self.cancel_paths(window, cx);
                false
            }
        }
    }
}

/// @brief 검사나 파일 대화상자의 완료 전에 입력 취소와 창 닫기를 모두 막는다.
#[test]
fn busy_dialog_preserves_draft_and_selection()
{
    for dirty in [false, true]
    {
        for cancel in [false, true]
        {
            assert_eq!(decision(false, dirty, cancel), Decision::Wait);
        }
    }
}

/// @brief 본창 닫기와 다른 탭의 Esc는 검토를 먼저 열고 초안을 폐기하지 않는다.
#[test]
fn only_an_explicit_cancel_can_drop_a_draft()
{
    assert_eq!(decision(true, true, false), Decision::Review);
    assert_eq!(decision(true, true, true), Decision::Cancel);
    assert_eq!(decision(true, false, false), Decision::Close);
}

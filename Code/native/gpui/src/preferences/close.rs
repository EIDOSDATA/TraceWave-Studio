//! @brief 환경설정의 적용 전 초안과 저장 도중의 본창·설정 창 닫기를 함께 보호한다.

use super::{App, Context, PreferencesView, Section, Window};

/// @brief 작업자 회수와 본창의 직접 종료에 앞서 미적용 설정이 있는 창으로 안내한다.
pub(crate) fn allow_main_close(cx: &mut App) -> bool
{
    for handle in cx.windows().into_iter().filter_map(|handle| handle.downcast::<PreferencesView>())
    {
        let allowed = handle.update(cx, |view, window, cx|
        {
            if view.request_close(window, cx)
            {
                return true;
            }
            if cx.active_window() != Some(window.window_handle())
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
    Close,
}

/// @brief 기록이 끝날 때까지 초안을 유지하며 암묵적인 취소는 허용하지 않는다.
fn decision(writing: bool, dirty: bool) -> Decision
{
    match (writing, dirty)
    {
        (true, _) => Decision::Wait,
        (false, true) => Decision::Review,
        (false, false) => Decision::Close,
    }
}

impl PreferencesView
{
    /// @brief 닫기 요청이 반복되어도 처음 편집하던 위치를 잃지 않는다.
    pub(crate) fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        match decision(self.writing, self.dirty())
        {
            Decision::Wait => false,
            Decision::Close => true,
            Decision::Review =>
            {
                if self.review.is_none()
                {
                    self.review = Some(window.focused(cx).unwrap_or_else(|| self.active_tab().clone()));
                    self.stop_capture();
                    self.commands.invalidate();
                }
                self.commands.focus_continue(window, cx);
                cx.notify();
                false
            }
        }
    }

    /// @brief 본문에 남은 편집 위치로 돌아가며 사라진 대상 대신 현재 탭을 선택한다.
    pub(super) fn resume(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(previous) = self.review.take()
        {
            self.commands.invalidate();
            if previous.is_rendered(window)
            {
                previous.focus(window, cx);
            }
            else
            {
                self.active_tab().focus(window, cx);
            }
            cx.notify();
        }
    }

    /// @brief 키 지정과 한글 조합을 먼저 처리한 다음 검색어 지우기와 창 닫기를 분리한다.
    pub(super) fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.writing
        {
            return;
        }
        if self.review.is_some()
        {
            self.resume(window, cx);
        }
        else if self.section == Section::Keyboard && self.shortcut_query.read(cx).focus.is_focused(window)
            && self.shortcut_query.read(cx).committed_value().is_some_and(|value| !value.is_empty())
        {
            self.shortcut_query.update(cx, |query, cx| query.replace_value("", cx));
        }
        else if self.request_close(window, cx)
        {
            window.remove_window();
        }
    }
}

/// @brief 두 창 모두 저장이 끝나고 미적용 편집이 없을 때만 즉시 닫힌다.
#[test]
fn closing_never_discards_pending_preferences()
{
    assert_eq!(decision(true, false), Decision::Wait);
    assert_eq!(decision(true, true), Decision::Wait);
    assert_eq!(decision(false, true), Decision::Review);
    assert_eq!(decision(false, false), Decision::Close);
}

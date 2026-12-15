//! @brief 객체 이름의 교정 안내를 현재 편집 중인 값에 맞추고 저장 오류와 분리한다.

use super::{Context, Entity, NameEdit, Note, Window, Workspace};
use gpui::{App, Subscription};
use tracewave_core::DesktopNameCheck;

/// @brief 같은 이름 편집기가 열려 있는 동안에만 확정된 입력을 다시 검사한다.
pub(super) struct Feedback
{
    check: DesktopNameCheck,
    attempted: bool,
    _watch: Subscription,
}

impl Feedback
{
    /// @brief 사용자가 적용하기 전에는 아직 작성 중인 이름에 경고를 띄우지 않는다.
    pub(super) fn new(check: DesktopNameCheck, name: &Entity<Note>, cx: &mut Context<Workspace>) -> Self
    {
        let watch = cx.observe(name, |workspace, _, cx|
        {
            if workspace.object_name.as_ref().is_some_and(|edit| edit.feedback.attempted)
            {
                cx.notify();
            }
        });
        Self { check, attempted: false, _watch: watch }
    }
}

/// @brief 한글 조합 중이거나 이미 적용한 이름에는 입력 오류를 표시하지 않는다.
fn candidate(attempted: bool, applied: bool, committed: Option<&str>) -> Option<&str>
{
    if !attempted || applied
    {
        return None;
    }
    committed
}

impl NameEdit
{
    /// @brief 이탈 검토와 입력 아래에 현재 원문의 같은 교정 방법을 제공한다.
    pub(in crate::workspace) fn name_issue(&self, cx: &App) -> Option<&'static str>
    {
        let name = candidate(self.feedback.attempted, self.applied, self.name.read(cx).committed_value())?;
        self.feedback.check.issue(name)
    }

    /// @brief 적용이 거절된 순간에만 입력 전체를 선택하고 이후의 입력 위치는 건드리지 않는다.
    pub(super) fn focus_invalid_name(&mut self, window: &mut Window, cx: &mut Context<Workspace>) -> bool
    {
        self.feedback.attempted = true;
        if self.name_issue(cx).is_none()
        {
            return false;
        }
        self.name.read(cx).focus.clone().focus(window, cx);
        self.name.update(cx, |note, cx| note.select_for_correction(window, cx));
        true
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 글자 조합은 비어 있는 확정 입력과 구분하며 앞뒤의 공백도 검사 대상으로 보존한다.
    #[test]
    fn checks_only_committed_drafts_after_apply()
    {
        assert_eq!(candidate(false, false, Some("선")), None);
        assert_eq!(candidate(true, false, None), None);
        assert_eq!(candidate(true, false, Some("")), Some(""));
        assert_eq!(candidate(true, false, Some(" 선 ")), Some(" 선 "));
        assert_eq!(candidate(true, true, Some("선")), None);
    }
}

//! @brief 도체 속성 적용 뒤 저장이 실패해도 이미 적용한 도면과 편집 제목을 일치시킨다.

use super::{Context, Error, GeometryProperties, Window, Workspace};
use crate::workspace::input_review::save_advice;

/// @brief 적용한 속성을 다시 편집하지 않고 실패한 단계만 재시도한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stage
{
    Editing,
    Save,
    Refresh,
}

impl Stage
{
    /// @brief 영수증이 생긴 뒤에는 입력 버리기와 중복 적용을 허용하지 않는다.
    pub(super) fn applied(self) -> bool
    {
        self != Self::Editing
    }

    /// @brief 같은 개정의 저장 여부를 확인하여 남은 작업을 안내한다.
    pub(super) fn action(self) -> &'static str
    {
        match self
        {
            Self::Editing => "적용 후 저장",
            Self::Save => "미저장 속성 저장",
            Self::Refresh => "저장한 속성 다시 읽기",
        }
    }

    /// @brief 적용 상태와 화면 갱신 상태를 출처의 편집 요약에서도 구분한다.
    pub(super) fn status(self) -> &'static str
    {
        match self
        {
            Self::Editing => "미적용",
            Self::Save => "적용됨 · 저장 필요",
            Self::Refresh => "저장됨 · 화면 갱신 필요",
        }
    }
}

impl Workspace
{
    /// @brief 새 개정을 다시 만들지 않고 도면과 선택 이름만 갱신해 저장 재시도를 준비한다.
    pub(super) fn property_error(&mut self, editor: &mut GeometryProperties, error: Error,
        window: &mut Window, cx: &mut Context<Self>) -> String
    {
        if !editor.stage.applied()
        {
            return error.to_string();
        }
        editor.apply_focus.focus(window, cx);
        let head = self.project.head();
        if !editor.controls.matches_revision(head)
        {
            return error.to_string();
        }
        let saved = self.project.saved_revision() == head;
        if saved && editor.stage != Stage::Refresh
        {
            editor.stage = Stage::Refresh;
            editor.renew_editor_controls();
        }
        let message = save_advice(&error, saved).map_or_else(|| error.to_string(), |advice| format!("{advice} · {error}"));
        if let Err(refresh) = self.sync_design(false)
        {
            return format!("{message} · 현재 개정의 도면 갱신 실패 · {refresh}");
        }
        if let Some(name) = self.drawing.name(editor.geometry)
        {
            editor.caption = name.to_owned();
        }
        message
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 같은 편집을 두 번 적용하지 않고 각각의 실패 시점에 맞는 단추를 표시한다.
    #[test]
    fn recovery_action_and_source_status_agree()
    {
        assert!(!Stage::Editing.applied());
        assert!(Stage::Save.applied());
        assert!(Stage::Refresh.applied());
        assert_eq!(Stage::Save.action(), "미저장 속성 저장");
        assert_eq!(Stage::Refresh.action(), "저장한 속성 다시 읽기");
        assert!(Stage::Refresh.status().starts_with("저장됨"));
    }
}

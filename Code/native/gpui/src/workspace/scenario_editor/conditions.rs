//! @brief 활성화 요청과 분리하여 선택한 설치 시나리오의 조건을 연다.

use super::{ScenarioEditor, Workspace};
use crate::workspace::{installation_editor::InstallationEditor, physical_navigation::can_leave};
use gpui::{Context, Window};
use uuid::Uuid;

impl ScenarioEditor
{
    /// @brief 이탈 확인을 띄운 동안 다른 탭을 눌러도 계속 편집 명령을 놓치지 않는다.
    pub(in crate::workspace) fn confirmation_focus(&self) -> Option<&gpui::FocusHandle>
    {
        self.closing.map(|_| &self.stay_focus)
    }

    /// @brief 기준 기판과 새 시나리오 양식에는 열 수 있는 저장 후보가 없다.
    pub(in crate::workspace) fn installation_candidate(&self) -> Option<Uuid>
    {
        if self.creation.is_some()
        {
            return None;
        }
        self.selected.id
    }
}

impl Workspace
{
    /// @brief 설치 조건 탭과 목록의 열기 단추에 같은 보호 규칙을 적용한다.
    /// @details 후보 선택은 유지하되 사유를 입력하거나 조합 중이면 검토와 적용을 마치기 전까지 떠나지 않는다.
    pub(in crate::workspace) fn open_selected_conditions(&mut self, id: Uuid, window: &mut Window,
        cx: &mut Context<Self>)
    {
        let Some(editor) = &mut self.scenario_editor else
        {
            return;
        };
        if editor.closing.is_some() || editor.installation_candidate() != Some(id)
        {
            return;
        }
        if !can_leave(editor.reason(cx).ok() == Some(""), editor.review.is_some(), editor.applied.is_some(),
            &mut editor.error, cx)
        {
            if editor.review.is_some()
            {
                editor.action_focus.focus(window, cx);
            }
            else
            {
                editor.reason_target.focus.focus(window, cx);
            }
            return;
        }
        let revision = editor.source.revision;
        let origin = editor.return_focus.clone();
        match InstallationEditor::for_candidate(self, revision, id, origin, window, cx)
        {
            Ok(conditions) =>
            {
                self.scenario_editor = None;
                self.installation_editor = Some(conditions);
            }
            Err(error) =>
            {
                if let Some(editor) = &mut self.scenario_editor
                {
                    editor.error = Some(error.to_string());
                }
            }
        }
        cx.notify();
    }
}

//! @brief 시나리오 목록에서 선택한 설치 조건과 처음 진입한 설계 도구를 함께 유지한다.

use super::{InstallationEditor, Source, Workspace};
use crate::workspace::scenario_editor::ScenarioEditor;
use gpui::{Context, FocusHandle, Window};
use tracewave_core::{Error, Project, Result};
use uuid::Uuid;

impl Source
{
    /// @brief 화면에 표시한 개정과 선택 ID가 일치할 때만 설치 조건을 조회한다.
    pub(super) fn for_candidate(project: &Project, revision: Uuid, id: Uuid) -> Result<Self>
    {
        if project.head() != revision || project.saved_revision() != revision
        {
            return Err(Error::Conflict("시나리오를 연 뒤 개정이 바뀌었습니다. 저장한 설계에서 다시 여십시오."));
        }
        Self::open(project, Some(id))
    }
}

impl InstallationEditor
{
    /// @brief 원본 조회를 마치기 전에는 기존 시나리오 창의 초점과 입력을 바꾸지 않는다.
    pub(in crate::workspace) fn for_candidate(workspace: &Workspace, revision: Uuid, id: Uuid,
        origin: Option<FocusHandle>, window: &mut Window, cx: &mut Context<Workspace>) -> Result<Self>
    {
        let source = Source::for_candidate(&workspace.project, revision, id)?;
        Ok(Self::new(source, workspace, origin, true, window, cx))
    }

    /// @brief 설치 조건을 버릴지 확인하는 동안은 탭 이동보다 계속 편집을 우선한다.
    pub(in crate::workspace) fn confirmation_focus(&self) -> Option<&FocusHandle>
    {
        self.departure.map(|_| &self.stay_focus)
    }

    /// @brief 설계에서 직접 연 경우와 시나리오에서 넘어온 경우를 구별한다.
    pub(in crate::workspace) fn from_scenario(&self) -> bool
    {
        self.from_scenario
    }
}

impl Workspace
{
    /// @brief 설치 조건에서 다른 후보를 확인했다면 마지막으로 본 후보에 맞춰 목록과 속성을 복원한다.
    pub(in crate::workspace) fn return_to_scenario(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(editor) = &self.installation_editor else
        {
            return;
        };
        let selected = editor.source.scenario;
        let origin = editor.return_focus.clone();
        match ScenarioEditor::from_saved(self, Some(selected), origin, window, cx)
        {
            Ok(scenario) =>
            {
                self.installation_editor = None;
                self.scenario_editor = Some(scenario);
            }
            Err(error) =>
            {
                if let Some(editor) = &mut self.installation_editor
                {
                    editor.error = Some(error.to_string());
                }
            }
        }
        cx.notify();
    }
}

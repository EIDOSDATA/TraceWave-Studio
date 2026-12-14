//! @brief 전계 연구 보고서에서 같은 연구의 진행 상태를 열고 최신 판정으로 돌아온다.

use super::{FocusHandle, Project, Selection, StudyView, Tab, Uuid, Workspace};
use crate::result_view::ResultView;
use crate::workspace::control;
use gpui::{Context, Div, div};

impl StudyView
{
    /// @brief 보고서에 고정한 선택만 전달하고 실행은 진행 화면의 명시적 명령으로 남긴다.
    pub(super) fn progress_button(&self, cx: &mut Context<Workspace>) -> Div
    {
        let Some(Selection::Native(id)) = self.selected else
        {
            return div();
        };
        let button = control("study-adaptive-progress", "이 연구의 진행 보기", 51);
        self.progress.track(Workspace::study_button(button, cx, move |workspace, window, cx|
        {
            workspace.open_field_progress(id, window, cx);
        }))
    }
}

impl ResultView
{
    /// @brief 다른 목록이나 과거 예제로 전환한 뒤에 도착한 진입 명령을 무시한다.
    pub(crate) fn selected_field_report(&self, id: Uuid) -> bool
    {
        self.tab == Tab::Studies && self.study.selected == Some(Selection::Native(id))
            && self.study.error.is_none() && self.study.report["specification"]["field_adaptive"].is_object()
    }

    /// @brief 후보 수가 변하지 않은 채 판정만 게시된 경우에도 같은 연구 보고서를 새로 읽는다.
    pub(crate) fn reload_field_report(&mut self, id: Uuid, project: &Project) -> FocusHandle
    {
        self.tab = Tab::Studies;
        self.study.selected = Some(Selection::Native(id));
        self.study.list(project);
        self.study.overview.handle()
    }
}

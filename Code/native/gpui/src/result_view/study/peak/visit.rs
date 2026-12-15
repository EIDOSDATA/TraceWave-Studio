//! @brief 같은 연구를 다시 열거나 다른 쌍으로 이동하면 이전 원문에 연결된 명령을 만료한다.

use super::{Selection, StudyView, Tab, Uuid, Value, Workspace, array, levels};
use crate::result_view::workbench::invoke;
use gpui::{Context, Div, Stateful, Window};

/// @brief 화면이 가리키던 연구와 게시 판정, 현재 원문의 세대를 함께 대조한다.
pub(super) struct Visit
{
    selected: Option<Selection>,
    artifact: Value,
    generation: Uuid,
}

impl Visit
{
    /// @brief 보고서가 만들어진 시점의 봉인 정보를 보관한다.
    pub(super) fn new(study: &StudyView) -> Self
    {
        Self
        {
            selected: study.selected,
            artifact: study.report["assessment_artifact"].clone(),
            generation: study.peak.generation,
        }
    }

    /// @brief 이전 쌍으로 돌아왔더라도 그때 받은 입력은 다시 적용하지 않는다.
    pub(super) fn matches(&self, study: &StudyView) -> bool
    {
        self.selected == study.selected && self.generation == study.peak.generation
            && self.artifact == study.report["assessment_artifact"]
    }

    /// @brief 원본 두 개를 다시 읽고 실패한 경우에도 새 쌍의 제목과 오류만 남긴다.
    pub(super) fn open(&self, workspace: &mut Workspace, index: usize, window: &mut Window,
        cx: &mut Context<Workspace>) -> bool
    {
        let scroll = workspace.scroll.clone();
        let focus = workspace.update_results(|view, project|
        {
            let study = &mut view.study;
            let Some(Selection::Native(id)) = self.selected else
            {
                return None;
            };
            if view.tab != Tab::Studies || !self.matches(study) || index >= study.peak.buttons.len()
            {
                return None;
            }
            let pair = array(&study.report["assessment"]["comparisons"]).get(index)?;
            levels(&study.report, pair)?;
            let proof = project.desktop_study_peak(id, &self.artifact, index).map_err(|error| error.to_string());
            study.peak.generation = Uuid::new_v4();
            study.peak.opened = Some((index, proof));
            study.peak.heading.reveal_after_layout(&scroll);
            Some(study.peak.heading.handle())
        }).flatten();
        if let Some(focus) = focus
        {
            focus.focus(window, cx);
            cx.notify();
            return true;
        }
        false
    }

    /// @brief 단추의 키보드 실행, 포인터와 접근성 명령은 같은 검증을 거친다.
    pub(super) fn button(self, button: Stateful<Div>, index: usize, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        invoke(button, cx, move |workspace, window, cx|
        {
            self.open(workspace, index, window, cx);
        })
    }
}

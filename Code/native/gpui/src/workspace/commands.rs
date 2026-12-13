//! @brief 명령 찾기의 문맥을 확인하고 작업 영역의 기존 편집과 조회를 연다.

use gpui::{Context, Window};

use crate::command_palette::Command;
use super::{Pane, Tool, Workspace};

impl Workspace
{
    /// @brief 현재 표시 위치와 저장 개정, 열린 초안 및 실제 선택을 함께 검사한다.
    pub(crate) fn command_blocker(&self, command: Command) -> Option<&'static str>
    {
        use Command::*;

        if matches!(command, Arc | Line | Endpoints | Rename | Properties | Stack | Surface | Scenario | Installation | Part)
        {
            if self.pane != Pane::Design
            {
                return Some("설계 화면에서 실행하십시오.");
            }
            if self.design_is_editing()
            {
                return Some("열린 편집을 적용하거나 취소하십시오.");
            }
            if self.project.head() != self.project.saved_revision()
            {
                return Some("현재 개정을 먼저 저장하십시오.");
            }
        }
        match command
        {
            Arc | Line if !self.drawing.has_board() || self.drawing.layers.is_empty() => Some("기판과 도체 층을 먼저 구성하십시오."),
            Endpoints if self.selected.is_none_or(|id| !self.drawing.has_editable_endpoint(id)) => Some("편집할 수 있는 끝점이 있는 도형을 선택하십시오."),
            Rename | Properties if self.selected.is_none() => Some("2D 설계에서 도형을 선택하십시오."),
            _ => None,
        }
    }

    /// @brief 명령마다 화면에서 제공하는 기존 동작으로 연결한다.
    pub(crate) fn execute_command(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>)
    {
        use Command::*;

        if self.command_blocker(command).is_some()
        {
            return;
        }
        match command
        {
            Arc => self.begin_geometry_draft(Tool::Arc,window,cx),
            Line => self.begin_geometry_draft(Tool::Line,window,cx),
            Endpoints =>
            {
                self.scroll.set_offset(Default::default());
                self.focus_saved_design(window,cx);
            }
            Rename =>
            {
                let focus = self.conductor_name_focus.get_or_insert_with(|| cx.focus_handle().tab_index(45).tab_stop(true)).clone();
                self.open_object_name("geometry",self.selected,focus,window,cx);
            }
            Properties => self.open_geometry_properties(window,cx),
            Stack => self.open_stack_editor(window, cx),
            Surface => self.open_surface_editor(window, cx),
            Scenario => self.open_scenario_editor(window, cx),
            Installation => self.open_installation_editor(window, cx),
            Part => self.open_part_editor(window, cx),
            Design => self.request_navigation(Pane::Design,window,cx),
            Results => self.request_navigation(Pane::Results,window,cx),
            Review => self.request_navigation(Pane::SolverReview,window,cx),
            Jobs => self.request_navigation(Pane::Jobs,window,cx),
            Preferences | Environment => {}
        }
        cx.notify();
    }
}

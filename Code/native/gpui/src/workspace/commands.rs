//! @brief 명령 찾기의 문맥을 확인하고 작업 영역의 기존 편집과 조회를 연다.

use gpui::{Context, Window};

use crate::command_palette::Command;
use super::{Pane, Tool, Workspace};

/// @brief 개별 이탈 확인이 없는 그리기·급전·결과 편집을 새 작업으로 가리지 않는다.
fn pending_command(command: Command, drawing: bool, port: bool, result: bool) -> Option<&'static str>
{
    use Command::*;

    match command
    {
        Design | Review | Jobs | Results if drawing => Some("열린 도형 편집을 적용하거나 취소하십시오."),
        Design | Review | Jobs | Results if port => Some("급전 편집을 적용하거나 취소하십시오."),
        Design | Review | Jobs if result => Some("결과의 편집을 적용하거나 취소하십시오."),
        _ => None,
    }
}

/// @brief 검색 중인 명령과 원래 화면의 작업을 구분하고 다른 화면의 편집기는 노출하지 않는다.
fn current_task(pane: Pane, drawing: Option<Tool>, renaming: bool) -> String
{
    let editor = match (pane, drawing, renaming)
    {
        (Pane::Design, Some(tool), _) => tool.title(),
        (Pane::Design, None, true) => "이름 바꾸기",
        _ => return pane.title().to_owned(),
    };
    format!("{} · {editor}", pane.title())
}

impl Workspace
{
    /// @brief 명령을 연 프로젝트와 작업만 읽고 입력 중인 이름과 수치는 원래 편집기에 둔다.
    pub(crate) fn command_location(&self) -> (gpui::SharedString, String)
    {
        let drawing = self.geometry_draft.as_ref().map(|draft| draft.active_tool());
        (self.title.clone(), current_task(self.pane, drawing, self.object_name.is_some()))
    }

    /// @brief 조회를 시작하는 작업대의 저장 개정과 이름을 원본 위치와 함께 고정한다.
    pub(crate) fn receipt_project(&self) -> crate::recovery::ReceiptProject
    {
        crate::recovery::ReceiptProject
        {
            source: self.project.desktop_request_source(),
            name: self.title.clone(),
            saved: self.project.saved_revision(),
        }
    }

    /// @brief 명령을 연 편집기와 일치하는 복귀 위치를 선택 도형이나 실행 명령과 구분한다.
    pub(crate) fn command_origin(&self, focus: &gpui::FocusHandle, cx: &gpui::App) -> Option<gpui::SharedString>
    {
        self.object_name.as_ref().and_then(|editor| editor.command_origin(focus, cx))
            .or_else(|| self.geometry_draft.as_ref().and_then(|draft| draft.command_origin(focus, cx)))
    }

    /// @brief 선택한 도체와 현재 편집 개정을 표시하고 저장한 원본과 혼동하지 않게 한다.
    pub(crate) fn command_context(&self) -> (String, String)
    {
        let head = self.project.head();
        let state = if head == self.project.saved_revision()
        {
            "저장 개정"
        }
        else
        {
            "미저장 편집 개정"
        };
        let revision = format!("{state} {head}");
        if self.pane == Pane::Design && let Some(name) = self.selected.and_then(|id| self.drawing.name(id))
        {
            return (format!("선택 도형 {name} · {}", self.title), revision);
        }
        (self.title.to_string(), revision)
    }

    /// @brief 현재 표시 위치와 저장 개정, 열린 초안 및 실제 선택을 함께 검사한다.
    pub(crate) fn command_blocker(&self, command: Command) -> Option<&'static str>
    {
        use Command::*;

        let port = self.port_view.as_ref().is_some_and(|view| view.editing() && !view.supports_input_review());
        let results = self.results.as_ref().is_some_and(|view| view.has_edit_draft());
        if let Some(reason) = pending_command(command, self.pane == Pane::Design && self.geometry_draft.is_some(),
            self.pane == Pane::Design && port, self.pane == Pane::Results && results)
        {
            return Some(reason);
        }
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
            Arc => self.begin_geometry_draft(Tool::Arc, window, cx),
            Line => self.begin_geometry_draft(Tool::Line, window, cx),
            Endpoints =>
            {
                self.scroll_to_design(cx);
                self.focus_saved_design(window, cx);
            }
            Rename =>
            {
                let focus = self.conductor_name_focus.get_or_insert_with(|| cx.focus_handle().tab_index(45).tab_stop(true)).clone();
                self.open_object_name("geometry", self.selected, focus, window, cx);
            }
            Properties => self.open_geometry_properties(window, cx),
            Stack => self.open_stack_editor(window, cx),
            Surface => self.open_surface_editor(window, cx),
            Scenario => self.open_scenario_editor(window, cx),
            Installation => self.open_installation_editor(window, cx),
            Part => self.open_part_editor(window, cx),
            Design => self.request_navigation(Pane::Design, window, cx),
            Results => self.request_navigation(Pane::Results, window, cx),
            Review => self.request_navigation(Pane::SolverReview, window, cx),
            Jobs => self.request_navigation(Pane::Jobs, window, cx),
            Receipts | Preferences | Environment => {}
        }
        cx.notify();
    }
}


#[cfg(test)]
mod tests
{
    use super::{Command, Pane, Tool, current_task, pending_command};

    /// @brief 명령 목록의 선택이 바뀌어도 검색을 연 도구 이름은 도면 도구와 같아야 한다.
    #[test]
    fn search_keeps_the_active_design_task()
    {
        assert_eq!(current_task(Pane::Design, None, false), "설계");
        assert_eq!(current_task(Pane::Design, None, true), "설계 · 이름 바꾸기");
        assert_eq!(current_task(Pane::Design, Some(Tool::Arc), false), "설계 · 원호 만들기");
        assert_eq!(current_task(Pane::Design, Some(Tool::Line), false), "설계 · 선 만들기");
    }

    /// @brief 결과나 해석 작업에서는 숨겨진 설계 초안을 현재 작업으로 표시하지 않는다.
    #[test]
    fn search_uses_the_displayed_pane()
    {
        assert_eq!(current_task(Pane::Results, Some(Tool::Line), false), "결과");
        assert_eq!(current_task(Pane::SolverReview, None, true), "실행 전 검토");
    }

    /// @brief 열린 편집을 가리는 전환과 기존 작업을 그대로 둔 분리 창 진입을 구분한다.
    #[test]
    fn pending_edit_keeps_the_original_input_visible()
    {
        for command in [Command::Review, Command::Results, Command::Jobs, Command::Design]
        {
            assert!(pending_command(command, true, false, false).is_some());
            assert!(pending_command(command, false, true, false).is_some());
            assert!(pending_command(command, false, false, false).is_none());
        }
        assert!(pending_command(Command::Review, false, false, true).is_some());
        assert!(pending_command(Command::Results, false, false, true).is_none());
        assert!(pending_command(Command::Environment, true, true, true).is_none());
        assert!(pending_command(Command::Preferences, true, true, true).is_none());
        assert!(pending_command(Command::Receipts, true, true, true).is_none());
    }
}

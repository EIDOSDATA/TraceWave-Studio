//! @brief 현재 창의 명령을 검색하고 기존 편집을 유지한 채 선택한 동작으로 연결한다.

use gpui::{Context, Entity, FocusHandle, KeyDownEvent, ScrollHandle, Subscription, Window, prelude::*};

use crate::Studio;
use crate::list_navigation::next_index;
use crate::note::Note;

mod actions;
mod catalog;
mod layout;
mod keys;
pub(crate) use keys::guard_repeat;
mod selection;
#[cfg(test)]
mod tests;
use actions::Activation;
use catalog::{ITEMS, Item, matches};
use selection::Selection;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Command
{
    Arc,
    Line,
    Endpoints,
    Rename,
    Properties,
    Stack,
    Surface,
    Scenario,
    Installation,
    Part,
    Design,
    Review,
    Results,
    Jobs,
    Receipts,
    Preferences,
    Environment,
}

pub(super) struct Palette
{
    query: Entity<Note>,
    selection: Selection,
    return_focus: FocusHandle,
    rows: ScrollHandle,
    viewport: (gpui::Size<gpui::Pixels>, gpui::Pixels),
    row_focus: Vec<FocusHandle>,
    focused_row: Option<usize>,
    _observe_query: Subscription,
}

impl Palette
{
    /// @brief 사용자가 설정한 바로 가기를 현재 검색에 반영한다.
    fn choices(&self, cx: &Context<Studio>) -> Vec<&'static Item>
    {
        matches(self.query.read(cx).value(), crate::preferences::current(cx).shortcuts)
    }

    /// @brief 검색 결과에서 선택한 명령을 찾고 첫 입력은 맨 위 행을 가리킨다.
    fn selected_index(&self, choices: &[&Item]) -> usize
    {
        choices.iter().position(|item| Some(item.command) == self.selection.selected()).unwrap_or_default()
    }

    /// @brief 단추를 그리기 전에 실제 초점과 선택을 일치시켜 Tab 직후의 Enter도 같은 행에 전달한다.
    pub(crate) fn sync_focus(&mut self, window: &mut Window, cx: &mut Context<Studio>)
    {
        if self.selection.update_shortcuts(crate::preferences::shortcut_generation(cx))
        {
            self.focused_row = None;
            self.rows.set_offset(Default::default());
            let input = self.query.read(cx).focus.clone();
            if !input.is_focused(window)
            {
                input.focus(window, cx);
            }
            return;
        }
        // @brief 창이나 글자 크기가 바뀔 때만 같은 행을 다시 노출해 수동 스크롤은 유지한다.
        let viewport = (window.viewport_size(), window.rem_size());
        let resized = self.viewport != viewport;
        self.viewport = viewport;
        let focused = self.row_focus.iter().position(|focus| focus.is_focused(window));
        if !resized && self.focused_row == focused
        {
            return;
        }
        self.focused_row = focused;
        if let Some(index) = focused
        {
            let choices = self.choices(cx);
            if let Some(item) = choices.get(index)
            {
                if self.selected_index(&choices) != index
                {
                    self.selection.choose(item.command);
                }
                self.rows.scroll_to_item(index);
            }
        }
        else if resized
        {
            let choices = self.choices(cx);
            if !choices.is_empty()
            {
                self.rows.scroll_to_item(self.selected_index(&choices));
            }
        }
    }

    /// @brief 텍스트 입력과 행에서 공통으로 사용하며 위아래 경계는 현재 목록 안에 둔다.
    fn move_selection(&mut self, key: &str, window: &mut Window, cx: &mut Context<Studio>)
    {
        let choices = self.choices(cx);
        let Some(index) = next_index(self.selected_index(&choices), choices.len(), key) else
        {
            return;
        };
        self.selection.choose(choices[index].command);
        self.rows.scroll_to_item(index);
        if !self.query.read(cx).focus.is_focused(window)
        {
            self.row_focus[index].focus(window, cx);
        }
        cx.notify();
    }
}

impl Studio
{
    /// @brief 호출 위치를 저장하고 현재 문맥의 명령 입력에 초점을 둔다.
    pub(super) fn open_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.command_palette.is_some()
        {
            return;
        }
        let return_focus = window.focused(cx).unwrap_or_else(|| self.command_button.clone());
        let query = cx.new(|cx| Note::new("command-query", "찾을 명령", cx).with_tab_index(1));
        let _observe_query = cx.observe_in(&query, window, |studio, editor, window, cx|
        {
            let note = editor.read(cx);
            if let Some(palette) = &mut studio.command_palette
                && palette.query == editor
                && palette.selection.update_query(note.value(), note.committed_value().is_none())
            {
                palette.rows.set_offset(Default::default());
                if !note.focus.is_focused(window)
                {
                    note.focus.clone().focus(window, cx);
                }
                cx.notify();
            }
        });
        let row_focus = (0..ITEMS.len()).map(|index|
        {
            cx.focus_handle().tab_index(10 + index as isize).tab_stop(true)
        }).collect();
        query.read(cx).focus.clone().focus(window, cx);
        let mut selection = Selection::new();
        selection.update_shortcuts(crate::preferences::shortcut_generation(cx));
        self.command_palette = Some(Palette
        {
            query, selection, return_focus,
            rows: ScrollHandle::new(), row_focus, focused_row: None, _observe_query,
            viewport: (window.viewport_size(), window.rem_size()),
        });
        cx.notify();
    }

    /// @brief 재지정한 단축키와 기본 단축키 중 현재 활성 조합만 처리한다.
    pub(super) fn open_palette_from_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if crate::preferences::ShortcutCommand::Palette.matches(crate::preferences::current(cx).shortcuts, &event.keystroke)
        {
            cx.stop_propagation();
            if !event.is_held
            {
                self.open_command_palette(window, cx);
            }
        }
    }

    /// @brief 조합과 텍스트 커서 이동은 입력기에 맡기고 목록 탐색과 취소만 받는다.
    fn palette_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(palette) = &mut self.command_palette else
        {
            return;
        };
        let query = palette.query.read(cx);
        if query.committed_value().is_none()
        {
            return;
        }
        let key = event.keystroke.key.as_str();
        if matches!(key, "enter" | "escape") && event.keystroke.modifiers.modified()
        {
            return;
        }
        let search = query.focus.is_focused(window);
        let row = palette.row_focus.iter().any(|focus| focus.is_focused(window));
        match key
        {
            "escape" => self.close_command_palette(window, cx),
            "enter" if search => self.run_palette_command(window, cx),
            "up" | "down" if search || row => palette.move_selection(key, window, cx),
            "home" | "end" if row => palette.move_selection(key, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// @brief 선택한 행이 지금 표시된 검색 결과에 남아 있는지 확인한 뒤 실행한다.
    fn activate_row(&mut self, command: Command, activation: Activation, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(palette) = &mut self.command_palette else
        {
            return;
        };
        let Some(index) = palette.choices(cx).iter().position(|item| item.command == command) else
        {
            return;
        };
        let execute = match activation
        {
            Activation::Mouse(count) => palette.selection.click(command, count),
            Activation::Focus | Activation::Execute =>
            {
                palette.selection.choose(command);
                matches!(activation, Activation::Execute)
            }
        };
        palette.rows.scroll_to_item(index);
        if execute
        {
            self.run_palette_command(window, cx);
        }
        else
        {
            palette.row_focus[index].focus(window, cx);
        }
        cx.notify();
    }

    /// @brief 실행하거나 닫을 때 검색을 호출한 입력기의 초점을 먼저 복원한다.
    pub(super) fn close_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(palette) = self.command_palette.take()
        {
            palette.return_focus.focus(window, cx);
            cx.notify();
        }
    }

    /// @brief 환경 메뉴와 프로젝트 명령의 실행 전제 조건을 구분한다.
    fn command_blocker(&self, command: Command, cx: &Context<Self>) -> Option<&'static str>
    {
        match command
        {
            Command::Preferences | Command::Environment => None,
            _ => self.workspace.as_ref().map_or(Some("프로젝트를 먼저 여십시오."), |workspace| workspace.read(cx).command_blocker(command)),
        }
    }

    /// @brief 실행하는 순간에 선택과 프로젝트 문맥을 다시 확인한다.
    fn run_palette_command(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(palette) = &self.command_palette else
        {
            return;
        };
        if !palette.selection.current_shortcuts(crate::preferences::shortcut_generation(cx))
            || palette.query.read(cx).committed_value().is_none()
        {
            return;
        }
        let choices = palette.choices(cx);
        let Some(selected) = choices.get(palette.selected_index(&choices)).map(|item| item.command) else
        {
            return;
        };
        if self.command_blocker(selected, cx).is_some()
        {
            palette.query.read(cx).focus.clone().focus(window, cx);
            cx.notify();
            return;
        }
        if selected == Command::Receipts
        {
            if let Some(workspace) = &self.workspace
            {
                let project = workspace.read(cx).receipt_project();
                let origin = palette.return_focus.clone();
                self.command_palette = None;
                self.open_request_lookup(project, origin, window, cx);
            }
            return;
        }
        self.close_command_palette(window, cx);
        match selected
        {
            Command::Preferences => self.show_preferences(cx),
            Command::Environment => self.show_environment(cx),
            _ =>
            {
                if let Some(workspace) = &self.workspace
                {
                    workspace.update(cx, |workspace, cx| workspace.execute_command(selected, window, cx));
                }
            }
        }
    }
}

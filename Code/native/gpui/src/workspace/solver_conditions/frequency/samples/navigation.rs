//! @brief 직접 지정한 주파수의 저장 순서에 따라 키보드와 쪽 이동을 처리한다.

use super::{Cursor, PAGE, Pane, Section, Workspace, rows, uuid};
use gpui::{Context, Keystroke, Window};
use uuid::Uuid;

/// @brief 표를 그린 뒤 선택이나 개정이 달라졌으면 같은 순번의 다른 표본으로 이동하지 않는다.
#[derive(Clone, Copy)]
pub(super) struct Source
{
    pub(super) condition: Uuid,
    pub(super) cursor: Cursor,
    pub(super) total: usize,
}

/// @brief 쪽 단추는 새 쪽 첫 줄을 선택하고 표 안의 키는 현재 줄을 기준으로 이동한다.
#[derive(Clone, Copy)]
pub(super) enum Command
{
    Row(usize),
    Previous,
    Next,
}

impl Cursor
{
    pub(in crate::workspace::solver_conditions::frequency) fn new(index: usize) -> Self
    {
        Self { index, token: Uuid::new_v4() }
    }

    /// @brief 현재 쪽의 첫 표본 위치를 구한다.
    pub(super) fn start(self) -> usize
    {
        self.index / PAGE * PAGE
    }
}

impl Source
{
    /// @brief 보조 키 조합과 표 밖의 단축키를 가로채지 않는다.
    pub(super) fn key(self, index: usize, stroke: &Keystroke) -> Option<Command>
    {
        if index >= self.total || stroke.modifiers.modified()
        {
            return None;
        }
        let last = self.total - 1;
        let destination = match stroke.key.as_str()
        {
            "enter" | "space" => index,
            "up" => index.saturating_sub(1),
            "down" => (index + 1).min(last),
            "pageup" => index.saturating_sub(PAGE),
            "pagedown" => index.saturating_add(PAGE).min(last),
            "home" => 0,
            "end" => last,
            _ => return None,
        };
        Some(Command::Row(destination))
    }

    /// @brief 이전 쪽으로 돌아오거나 표본 수가 같은 다른 조건을 열어도 과거 명령을 거절한다.
    pub(super) fn destination(self, condition: Uuid, cursor: Cursor, total: usize, command: Command) -> Option<usize>
    {
        if condition != self.condition || cursor != self.cursor || total != self.total || cursor.index >= total
        {
            return None;
        }
        let destination = match command
        {
            Command::Row(index) => index,
            Command::Previous => cursor.start().checked_sub(PAGE)?,
            Command::Next => cursor.start().checked_add(PAGE)?,
        };
        (destination < total).then_some(destination)
    }
}

impl Workspace
{
    /// @brief 현재 본문의 선택만 바꾸며 편집기, 저장 대기 내용과 기존 결과에는 손대지 않는다.
    pub(super) fn select_frequency_sample(&mut self, source: Source, command: Command, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.pane != Pane::Conditions || self.has_input_review()
        {
            return;
        }
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        if view.section != Section::Frequency || view.revision() != Some(self.project.saved_revision())
            || view.error.is_some() || view.creation.is_open() || view.editing_conditions()
            || view.target_comparison.is_open() || view.historical.is_open()
        {
            return;
        }
        let Some(id) = view.selected else
        {
            return;
        };
        let Some(condition) = rows(&view.report["saved"]).iter().find(|row| uuid(&row["id"]) == Some(id)) else
        {
            return;
        };
        let total = rows(&condition["settings"]["frequency_hz"]["points"]).len();
        let table = &mut view.frequency;
        let Some(next) = source.destination(id, table.cursor, total, command) else
        {
            return;
        };
        if !table.entries.handle(0).is_rendered(window)
        {
            return;
        }
        if next != table.cursor.index
        {
            table.cursor = Cursor::new(next);
        }
        match command
        {
            Command::Row(_) => table.entries.focus(next, window, cx),
            Command::Next if next + PAGE < total => table.next.focus(window, cx),
            Command::Previous if next > 0 => table.previous.focus(window, cx),
            Command::Next => table.previous.focus(window, cx),
            Command::Previous => table.next.focus(window, cx),
        }
        cx.notify();
    }
}

//! @brief 원문 포트와 복소 표본을 같은 키로 읽되 선택한 칸은 각 검토 초안에 둔다.

mod jump;
mod layout;

pub(super) use jump::Jump;

#[cfg(test)]
mod tests;

use super::{Draft, FocusHandle, ImportView, ROWS_PER_PAGE, Tab, Uuid, Workspace, array};
use crate::result_view::ResultView;
use gpui::{Context, Div, KeyDownEvent, Pixels, ScrollHandle, Size, Stateful, prelude::*};
use std::cell::Cell;
use std::rc::Rc;

/// @brief 주파수, 실수, 허수, 크기, 상태, 출처는 모든 표본에 공통이다.
const SAMPLE_COLUMNS: usize = 6;

/// @brief 표본은 페이지와 무관한 원문 순번으로 기억한다.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Position
{
    row: usize,
    column: usize,
}

impl Position
{
    /// @brief 표 끝에서는 같은 칸에 머물고 다른 명령은 창으로 돌려보낸다.
    fn step(mut self, key: &str, rows: usize, columns: usize) -> Option<Self>
    {
        let last_row = rows.checked_sub(1)?;
        let last_column = columns.checked_sub(1)?;
        match key
        {
            "left" => self.column = self.column.saturating_sub(1),
            "right" => self.column = self.column.saturating_add(1),
            "up" => self.row = self.row.saturating_sub(1),
            "down" => self.row = self.row.saturating_add(1),
            "home" => self.column = 0,
            "end" => self.column = last_column,
            _ => return None,
        }
        self.row = self.row.min(last_row);
        self.column = self.column.min(last_column);
        Some(self)
    }
}

/// @brief 표마다 선택 위치와 마지막으로 노출한 화면 크기를 구분한다.
#[derive(Clone, Default)]
pub(super) struct Reader
{
    position: Position,
    scroll: ScrollHandle,
    shown: Rc<Cell<Option<Size<Pixels>>>>,
}

impl Reader
{
    /// @brief 페이지 단추로 이동할 때는 열을 유지하고 새 쪽의 첫 행을 고른다.
    pub(super) fn select_row(&mut self, row: usize)
    {
        self.position.row = row;
        self.shown.set(None);
    }

    /// @brief 채널이 달라져도 같은 열을 유지하되 사라진 입력 기준 열만 왼쪽으로 옮긴다.
    fn set_reference_count(&mut self, references: usize)
    {
        self.position.column = self.position.column.min(SAMPLE_COLUMNS + references - 1);
        self.shown.set(None);
    }

    /// @brief 선택과 검토 요청이 같은 쪽을 가리키도록 시작점을 한 번만 계산한다.
    pub(super) fn page(&self) -> usize
    {
        self.position.row / ROWS_PER_PAGE * ROWS_PER_PAGE
    }
}

impl Draft
{
    /// @brief 가변 참조 임피던스는 반사 채널에서 한 열, 전달 채널에서 두 열이다.
    pub(super) fn reference_columns(&self) -> usize
    {
        if self.review["descriptor"]["z0_frequency_dependent"] == true
        {
            1 + usize::from(self.channel[0] != self.channel[1])
        }
        else
        {
            0
        }
    }

    /// @brief 전달에서 반사로 바꾸면 사라진 입력 기준 열을 남은 출력 기준 열로 옮긴다.
    pub(super) fn limit_sample_column(&mut self)
    {
        self.samples.set_reference_count(self.reference_columns());
    }
}

/// @brief 같은 검토 안에서 포트와 표본의 위치를 서로 덮어쓰지 않는다.
#[derive(Clone, Copy)]
pub(super) enum Area
{
    Ports,
    Samples,
}

enum Move<'a>
{
    Key(&'a str),
    Click(Position),
}

impl Area
{
    /// @brief 파일 선택이나 편집을 시작했거나 새 검토로 교체된 뒤 들어온 입력을 거른다.
    fn select(self, view: &mut ResultView, token: Uuid, action: Move<'_>, scroll: &ScrollHandle) -> Option<FocusHandle>
    {
        let import = &mut view.import;
        if view.tab != Tab::Import || import.pending.is_some() || import.csv_editor.is_some() || import.port_editor.is_some()
        {
            return None;
        }
        let draft = import.draft.as_mut().filter(|draft| draft.command == token)?;
        let (reader, focus, rows, columns) = match self
        {
            Self::Ports =>
            {
                let rows = array(&draft.review["descriptor"]["port_ids"]).len();
                (&mut draft.ports, &import.conditions_focus, rows, 6)
            }
            Self::Samples =>
            {
                let rows = draft.sample_count();
                let columns = SAMPLE_COLUMNS + draft.reference_columns();
                (&mut draft.samples, &import.review_focus, rows, columns)
            }
        };
        reader.position = match action
        {
            Move::Click(point) if point.row < rows && point.column < columns => point,
            Move::Click(_) => return None,
            Move::Key(key) => reader.position.step(key, rows, columns)?,
        };
        reader.shown.set(None);
        focus.reveal_after_layout(scroll);
        Some(focus.handle())
    }

    /// @brief 표 제목의 기존 탭 정지점만 사용하고 자식 페이지 단추나 조합키를 가로채지 않는다.
    pub(super) fn track(self, import: &ImportView, token: Uuid, section: Stateful<Div>, cx: &mut Context<Workspace>) -> Div
    {
        let focus = match self
        {
            Self::Ports => &import.conditions_focus,
            Self::Samples => &import.review_focus,
        };
        let handle = focus.handle();
        let visit = import.visit;
        focus.track(section.on_key_down(cx.listener(move |workspace, event: &KeyDownEvent, window, cx|
        {
            if !handle.is_focused(window) || event.keystroke.modifiers.modified()
            {
                return;
            }
            let key = event.keystroke.key.as_str();
            if matches!(self, Self::Samples) && key.len() == 1 && key.as_bytes()[0].is_ascii_digit()
                && visit.active(workspace, window, cx)
                && let Some(input) = workspace.update_results(|view, _| view.import.begin_jump(key, cx)).flatten()
            {
                input.focus(window, cx);
                window.prevent_default();
                cx.stop_propagation();
                cx.notify();
                return;
            }
            let action = Move::Key(key);
            let scroll = workspace.scroll.clone();
            if workspace.update_results(|view, _| self.select(view, token, action, &scroll)).flatten().is_some()
            {
                cx.stop_propagation();
                cx.notify();
            }
        })))
    }
}

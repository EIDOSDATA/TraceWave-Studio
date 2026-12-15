//! @brief 표본 번호의 초점과 실제 작업 영역 크기가 바뀌었을 때만 가려진 행을 드러낸다.

use super::{PAGE, Workspace};
use crate::workspace::focus_reveal;
use gpui::{Context, Div, FocusHandle, Pixels, ScrollHandle, Size, Window};
use std::cell::Cell;
use std::rc::Rc;

/// @brief 한 쪽에서 쓰는 초점만 만들고 노출 여부는 전체 목록의 순번으로 구별한다.
pub(in crate::workspace::solver_conditions::frequency) struct RowFocus
{
    handles: [FocusHandle; PAGE],
    scroll: ScrollHandle,
    shown: Rc<Cell<Option<(usize, Size<Pixels>)>>>,
}

impl RowFocus
{
    /// @brief Tab 순서는 앞쪽의 페이지 단추에 이어지며 실제 정지점은 선택한 행만 가진다.
    pub(in crate::workspace::solver_conditions::frequency) fn new(scroll: &ScrollHandle, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            handles: std::array::from_fn(|_| cx.focus_handle().tab_index(46)),
            scroll: scroll.clone(),
            shown: Rc::default(),
        }
    }

    /// @brief 조건을 바꾸거나 같은 행을 다시 고르면 현재 위치에서 노출을 재검사한다.
    pub(in crate::workspace::solver_conditions::frequency) fn clear(&self)
    {
        self.shown.set(None);
    }

    pub(super) fn handle(&self, index: usize) -> FocusHandle
    {
        self.handles[index % PAGE].clone()
    }

    /// @brief 다음 쪽의 같은 줄로 이동할 때도 전체 순번에 맞춰 위치를 갱신한다.
    pub(super) fn focus(&self, index: usize, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.clear();
        self.handle(index).focus(window, cx);
    }

    /// @brief 선택 행의 모든 열이 보이도록 하되 같은 크기에서 사용자가 직접 스크롤하면 그대로 둔다.
    pub(super) fn track(&self, index: usize, row: Div) -> Div
    {
        let handle = self.handle(index);
        let shown = self.shown.clone();
        let scroll = self.scroll.clone();
        row.on_children_prepainted(move |cells, window, _|
        {
            if !handle.is_focused(window)
            {
                if shown.get().is_some_and(|(previous, _)| previous == index)
                {
                    shown.set(None);
                }
                return;
            }
            let Some(bounds) = cells.iter().copied().reduce(|area, cell| area.union(&cell)) else
            {
                return;
            };
            let current = (index, scroll.bounds().size);
            if shown.replace(Some(current)) != Some(current)
            {
                focus_reveal::reveal(&scroll, bounds, window);
            }
        })
    }
}

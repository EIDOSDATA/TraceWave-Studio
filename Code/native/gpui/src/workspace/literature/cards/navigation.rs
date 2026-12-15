//! @brief 원본 순서와 초안 연결을 유지한 채 현재 검색 결과 안에서만 문헌 카드를 이동한다.

use super::{LiteratureView, Workspace, matches_query, rows};
use super::super::FocusTarget;
use crate::list_navigation::next_index;
use gpui::{Context, FocusHandle, KeyDownEvent, ScrollHandle, Window};
use serde_json::Value;

#[cfg(test)]
mod tests;

pub(in super::super) struct CardList
{
    pub(super) scroll: ScrollHandle,
    pub(super) search: FocusTarget,
    pub(super) choices: Vec<FocusTarget>,
}

impl CardList
{
    /// @brief 각 초점은 검색 순위와 관계없이 원본 카드에 연결하고 왼쪽 목록만 스크롤한다.
    pub(in super::super) fn new(count: usize, input: FocusHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Self
    {
        /// @brief 카드와 검색의 초점 복귀에는 같은 목록의 현재 배치를 사용한다.
        fn area<'a>(workspace: &'a Workspace, _: &Window) -> &'a ScrollHandle
        {
            workspace.literature.as_ref().map_or(&workspace.scroll, |view| &view.card_list.scroll)
        }
        let search = FocusTarget::observe(input, window, cx, area);
        let choices = (0..count).map(|index|
        {
            FocusTarget::in_area(33 + index as isize, window, cx, area)
        }).collect();
        Self { scroll: ScrollHandle::new(), search, choices }
    }
}

/// @brief 목록을 그릴 때와 키를 처리할 때 같은 필터에서 원본 인덱스를 구한다.
pub(super) fn matching(cards: &[Value], query: &str) -> Vec<usize>
{
    cards.iter().enumerate().filter_map(|(index, card)|
    {
        matches_query(card, query).then_some(index)
    }).collect()
}

/// @brief 검색 칸은 위아래 키로 양 끝에 진입하고 행에서는 실제 초점이 있는 카드부터 이동한다.
fn destination(visible: &[usize], focused: Option<usize>, key: &str) -> Option<usize>
{
    if let Some(index) = focused
    {
        let position = visible.iter().position(|&row| row == index)?;
        return Some(visible[next_index(position, visible.len(), key)?]);
    }
    match key
    {
        "down" => visible.first().copied(),
        "up" => visible.last().copied(),
        _ => None,
    }
}

impl LiteratureView
{
    /// @brief 실제로 선택이 바뀔 때만 이전 카드의 PDF 응답과 검토를 무효화하고 상세 보기는 유지한다.
    pub(super) fn select_card(&mut self, index: usize, window: &mut Window, cx: &mut Context<Workspace>)
    {
        if self.selected != index
        {
            self.selected = index;
            let details = self.details;
            self.clear_card_state();
            self.details = details;
            cx.notify();
        }
        self.card_list.choices[index].focus(window, cx);
    }
}

impl Workspace
{
    /// @brief 조합과 수정 키는 입력기에 맡기고 Esc는 검색어와 카드별 초안을 유지한다.
    pub(super) fn navigate_cards(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.literature else
        {
            return;
        };
        let search = view.search.read(cx);
        let key = event.keystroke.key.as_str();
        if event.keystroke.modifiers.modified() || !matches!(key, "up" | "down" | "home" | "end" | "escape")
        {
            return;
        }
        let Some(query) = search.committed_value() else
        {
            return;
        };
        let focused = view.card_list.choices.iter().position(|row| row.handle().is_focused(window));
        if focused.is_none() && !search.focus.is_focused(window)
        {
            return;
        }
        if key == "escape" && focused.is_some()
        {
            cx.stop_propagation();
            view.card_list.search.focus(window, cx);
            return;
        }
        let visible = matching(rows(&view.context["cards"]), query);
        if let Some(index) = destination(&visible, focused, key)
        {
            cx.stop_propagation();
            view.select_card(index, window, cx);
        }
    }
}

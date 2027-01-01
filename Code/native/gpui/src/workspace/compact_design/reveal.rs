//! @brief 글자 크기와 배치가 바뀐 첫 프레임에서만 편집 입력의 실제 위치를 확인한다.

use super::Workspace;
use crate::note::Note;
use crate::workspace::focus_reveal;
use gpui::{Bounds, Context, Div, Entity, FocusHandle, Pixels, Size, Window, div, prelude::*};
use std::cell::RefCell;

/// @brief 사용자의 수동 스크롤 위치는 다시 노출할 조건에서 제외한다.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct FieldFrame
{
    pub(super) viewport: Size<Pixels>,
    pub(super) text: Pixels,
    pub(super) work_area: Bounds<Pixels>,
    pub(super) feedback_height: Option<Pixels>,
}

/// @brief 초점이 같은 동안 수동으로 움직인 도면을 입력 위치로 반복해서 되감지 않는다.
pub(super) fn needs_reveal(previous: Option<FieldFrame>, current: FieldFrame, same_field: bool) -> bool
{
    !same_field || previous != Some(current)
}

/// @brief 편집기마다 별도 초안이나 임시 값 없이 마지막으로 표시한 초점만 기억한다.
#[derive(Default)]
pub(super) struct FocusedField
{
    current: RefCell<Option<(FocusHandle, FieldFrame)>>,
}

impl FocusedField
{
    /// @brief 사라진 입력이나 다른 창으로 옮긴 초점이 탭 전환을 좌우하지 않게 한다.
    pub(super) fn is_focused(&self, window: &Window) -> bool
    {
        self.current.borrow().as_ref().is_some_and(|(focus, _)| focus.is_focused(window))
    }

    /// @brief 확인 카드를 왕복한 경우에도 처음 돌아온 필드는 다시 노출한다.
    pub(super) fn forget_blurred(&self, window: &Window)
    {
        if !self.is_focused(window)
        {
            self.current.borrow_mut().take();
        }
    }

    /// @brief 초점, 배율, 실제 보이는 영역과 교정 안내 높이의 변화만 한 번씩 처리한다.
    fn changed(&self, focus: &FocusHandle, frame: FieldFrame) -> bool
    {
        let mut current = self.current.borrow_mut();
        let same_field = current.as_ref().is_some_and(|(previous, _)| previous == focus);
        if !needs_reveal(current.as_ref().map(|(_, frame)| *frame), frame, same_field)
        {
            return false;
        }
        *current = Some((focus.clone(), frame));
        true
    }
}

/// @brief 입력 바로 아래에 교정 안내가 있을 때만 간격과 안내 전체를 포함한다.
pub(super) fn input_region(parts: &[Bounds<Pixels>]) -> Option<(Bounds<Pixels>, Option<Pixels>)>
{
    let field = *parts.first()?;
    let feedback = parts.get(1);
    Some((feedback.map_or(field, |alert| field.union(alert)), feedback.map(|alert| alert.size.height)))
}

/// @brief 입력과 교정 안내를 함께 보이게 하되 스크롤로 달라진 위치는 다시 맞추지 않는다.
pub(in crate::workspace) fn tracked_input(field: &Entity<Note>, cx: &Context<Workspace>) -> Div
{
    let workspace = cx.weak_entity();
    let focus = field.read(cx).focus.clone();
    div().min_w_0().w_full().child(field.clone()).on_children_prepainted(move |bounds, window, cx|
    {
        if !focus.is_focused(window)
        {
            return;
        }
        let (Some(workspace), Some((target, feedback_height))) = (workspace.upgrade(), input_region(&bounds)) else
        {
            return;
        };
        let view = workspace.read(cx);
        let frame = FieldFrame
        {
            viewport: window.viewport_size(),
            text: window.rem_size(),
            work_area: view.scroll.bounds(),
            feedback_height,
        };
        if view.compact_design.fields.changed(&focus, frame)
        {
            focus_reveal::reveal(&view.scroll, target, window);
        }
    })
}

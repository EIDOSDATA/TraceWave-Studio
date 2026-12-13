//! @brief 도형 행의 단축키와 초점 복귀를 관리한다.

use super::{PAGE_SIZE, Workspace};
use crate::preferences::{ShortcutCommand, current};
use gpui::{Context, Div, FocusHandle, KeyDownEvent, Pixels, Subscription, Window, div, prelude::*, px};
use std::cell::Cell;
use std::rc::Rc;
use uuid::Uuid;

/// @brief 쪽을 넘겨도 여섯 개의 초점만 보관하고 도형 ID는 매번 현재 행에서 읽는다.
pub(in crate::workspace) struct EntityRows
{
    handles: [FocusHandle; PAGE_SIZE],
    pending: Rc<Cell<Option<usize>>>,
    _subscriptions: [Subscription; PAGE_SIZE],
}

impl EntityRows
{
    pub(in crate::workspace) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let handles = std::array::from_fn(|_| cx.focus_handle().tab_index(30).tab_stop(true));
        let pending = Rc::new(Cell::new(None));
        let subscriptions = std::array::from_fn(|index| {
            let pending = pending.clone();
            cx.on_focus(&handles[index], window, move |_, _, cx| {
                pending.set(Some(index));
                cx.notify();
            })
        });
        Self { handles, pending, _subscriptions: subscriptions }
    }
}

/// @brief 이미 보이는 행은 그대로 두고 화면 위아래로 가려진 만큼만 이동한다.
fn offset_delta(top: Pixels, bottom: Pixels, row_top: Pixels, row_bottom: Pixels) -> Pixels
{
    if row_top < top
    {
        top - row_top
    }
    else if row_bottom > bottom
    {
        bottom - row_bottom
    }
    else
    {
        px(0.)
    }
}

impl Workspace
{
    /// @brief 초점이 이동한 직후에만 보이는 범위를 조정해 수동 스크롤을 방해하지 않는다.
    pub(super) fn entity_rows(&self, start: usize, rows: Vec<Uuid>, cx: &mut Context<Self>) -> Div
    {
        let scroll = self.scroll.clone();
        div().flex().flex_col().gap_1().min_w_0()
            .when_some(self.entity_focus.as_ref(), |list, focus| {
                let pending = focus.pending.clone();
                list.on_children_prepainted(move |bounds, window, _| {
                    if let Some(row) = pending.take().and_then(|index| bounds.get(index))
                    {
                        let viewport = scroll.bounds();
                        let dy = offset_delta(viewport.top() + px(6.), viewport.bottom() - px(6.), row.top(), row.bottom());
                        if dy != px(0.)
                        {
                            let mut offset = scroll.offset();
                            offset.y += dy;
                            scroll.set_offset(offset);
                            window.on_next_frame(|window, _| window.refresh());
                        }
                    }
                })
            })
            .children(rows.into_iter().enumerate().map(|(index, id)| {
                let name = self.drawing.name(id).unwrap_or("이름 없는 도형");
                let text = format!("{:02}   {name}", start + index + 1);
                self.entity_button(format!("design-object-{id}"), text, id, cx)
                    .when_some(self.entity_focus.as_ref(), |row, slots| {
                        let focus = slots.handles[index].clone();
                        row.track_focus(&focus).on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                            if ShortcutCommand::Rename.matches(current(cx).shortcuts, &event.keystroke)
                            {
                                view.rename_navigation_row(id, focus.clone(), window, cx);
                                cx.stop_propagation();
                            }
                        }))
                    })
            }))
    }
}

#[cfg(test)]
mod tests
{
    use super::{offset_delta, px};

    /// @brief 위와 아래로 벗어난 행의 방향과 이미 보이는 행의 고정 위치를 검사한다.
    #[test]
    fn reveal_only_clipped_rows()
    {
        let delta = |start, end| offset_delta(px(30.), px(240.), px(start), px(end));
        assert_eq!(delta(20., 50.), px(10.));
        assert_eq!(delta(221., 251.), px(-11.));
        assert_eq!(delta(30., 60.), px(0.));
        assert_eq!(delta(210., 240.), px(0.));
    }
}

//! @brief 좁은 창의 단면과 구성 표에서 한 번에 읽을 수 있는 실제 선택 범위를 구한다.

use super::{Entry, Place, Selection};
use crate::workspace::focus_reveal;
use gpui::{Bounds, Div, IntoElement, Pixels, ScrollHandle, Size, div, prelude::*, px};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use uuid::Uuid;

type Rect = Bounds<Pixels>;
type Visit = (Uuid, Place, Size<Pixels>, Pixels);
pub(super) type Shown = Rc<Cell<Option<Visit>>>;

/// @brief 휠로 바뀐 문서 좌표는 같은 방문으로 취급하고, 글자 크기나 본문 크기가 달라지면 다시 측정한다.
fn needs_reveal(shown: &Shown, visit: Visit) -> bool
{
    shown.replace(Some(visit)) != Some(visit)
}

struct Row
{
    layer: Uuid,
    bounds: Rect,
}

#[derive(Default)]
struct Measurements
{
    rows: Vec<Row>,
    focus: Option<(Uuid, Place, Rect)>,
}

/// @brief 전체가 길면 같은 층의 두 위치를, 두 위치도 멀면 초점이 있는 행을 먼저 보인다.
fn region(rows: &[Row], layer: Uuid, focus: Rect, height: Pixels) -> Rect
{
    let mut all = focus;
    let mut pair = focus;
    for row in rows
    {
        all = all.union(&row.bounds);
        if row.layer == layer
        {
            pair = pair.union(&row.bounds);
        }
    }
    // focus_reveal::reveal은 위아래에 각각 6px를 남긴다.
    [all, pair].into_iter().find(|area| area.size.height + px(12.) <= height).unwrap_or(focus)
}

/// @brief 한 배치에서 측정한 행만 모으고 스크롤 위치는 초점 변경과 별개로 둔다.
pub(in crate::workspace::stack_editor) struct Comparison
{
    scroll: ScrollHandle,
    measured: Option<Rc<RefCell<Measurements>>>,
    shown: Shown,
}

impl Selection
{
    pub(in crate::workspace::stack_editor) fn comparison(&self, scroll: &ScrollHandle, together: bool) -> Comparison
    {
        if !together
        {
            self.shown.set(None);
        }
        Comparison
        {
            scroll: scroll.clone(),
            measured: together.then(Default::default),
            shown: self.shown.clone(),
        }
    }
}

impl Comparison
{
    pub(in crate::workspace::stack_editor) fn together(&self) -> bool
    {
        self.measured.is_some()
    }

    /// @brief 나란히 놓은 경우에만 개별 자동 스크롤을 대신한다. 단추의 기존 초점은 그대로 쓴다.
    pub(in crate::workspace::stack_editor) fn track(&self, entry: &Entry, place: Place, child: impl IntoElement) -> Div
    {
        let target = match place
        {
            Place::Strip => &entry.strip,
            Place::Table => &entry.table,
        };
        let Some(measured) = self.measured.clone() else
        {
            return target.track(&self.scroll, child);
        };
        let layer = entry.id;
        let focus = target.focus.clone();
        div().min_w_0().child(child).on_children_prepainted(move |children, window, _|
        {
            if let Some(&bounds) = children.first()
            {
                let mut measurements = measured.borrow_mut();
                measurements.rows.push(Row { layer, bounds });
                if focus.is_focused(window)
                {
                    measurements.focus = Some((layer, place, bounds));
                }
            }
        })
    }

    /// @brief 자식 배치가 끝나면 한 번만 조정한다. 같은 행을 읽으면서 휠로 이동한 위치는 유지한다.
    pub(in crate::workspace::stack_editor) fn reveal(self, panel: Div) -> Div
    {
        let Some(measured) = self.measured else
        {
            return panel;
        };
        panel.on_children_prepainted(move |_, window, _|
        {
            let measurements = measured.take();
            let Some((id, place, focus)) = measurements.focus else
            {
                self.shown.set(None);
                return;
            };
            let size = self.scroll.bounds().size;
            let current = (id, place, size, window.rem_size());
            if needs_reveal(&self.shown, current)
            {
                focus_reveal::reveal(&self.scroll, region(&measurements.rows, id, focus, size.height), window);
            }
        })
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use gpui::{point, size};

    /// @brief 역순 단면과 정순 표가 모두 들어가면 네 곳을, 공간이 줄면 같은 ID와 초점 순으로 보인다.
    #[test]
    fn opposite_order_prefers_the_whole_comparison_then_matching_layer_then_focus()
    {
        let upper = Uuid::from_u128(3);
        let base = Uuid::from_u128(14);
        let row = |layer, x, y| Row { layer, bounds: Bounds::new(point(px(x), px(y)), size(px(180.), px(40.))) };
        let rows = [row(upper, 0., 100.), row(base, 0., 160.), row(base, 200., 80.), row(upper, 200., 140.)];
        let all = rows[1].bounds.union(&rows[2].bounds);
        let pair = rows[0].bounds.union(&rows[3].bounds);
        for focus in [rows[0].bounds, rows[3].bounds]
        {
            assert_eq!(region(&rows, upper, focus, px(132.)), all);
            assert_eq!(region(&rows, upper, focus, px(131.)), pair);
            assert_eq!(region(&rows, upper, focus, px(92.)), pair);
            assert_eq!(region(&rows, upper, focus, px(91.)), focus);
        }
    }

    /// @brief 같은 층에서 같은 크기로 다시 그려도 스크롤을 되돌리지 않는다.
    #[test]
    fn revisiting_a_layer_or_resizing_reveals_it_without_chasing_manual_scroll()
    {
        let shown = Shown::default();
        let layer = Uuid::from_u128(3);
        let body = size(px(692.), px(259.));
        let visit = (layer, Place::Strip, body, px(20.));
        assert!(needs_reveal(&shown, visit));
        assert!(!needs_reveal(&shown, visit));
        assert!(needs_reveal(&shown, (layer, Place::Table, body, px(20.))));
        assert!(needs_reveal(&shown, (layer, Place::Table, body, px(16.))));
        assert!(needs_reveal(&shown, (layer, Place::Table, size(px(692.), px(360.)), px(16.))));
        shown.set(None);
        assert!(needs_reveal(&shown, visit));
    }
}

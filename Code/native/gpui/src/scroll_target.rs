//! @brief 스크롤 영역에서 초점이 이동하거나 본문 크기가 바뀔 때만 가려진 항목을 드러낸다.

use gpui::{Context, Div, FocusHandle, IntoElement, Pixels, ScrollHandle, Size, Subscription, Window, div, prelude::*, px};
use std::cell::Cell;
use std::rc::Rc;

/// @brief 창의 초점 통지와 실제 배치를 함께 확인해 고정 탭과 하단 명령을 피한다.
pub(super) struct Target
{
    pub(super) focus: FocusHandle,
    pending: Rc<Cell<bool>>,
    previous: Rc<Cell<Option<Size<Pixels>>>>,
    _watch: Subscription,
}

impl Target
{
    /// @brief 검색 입력과 일반 단추가 각자의 초점 핸들을 유지한다.
    pub(super) fn new<V: 'static>(focus: FocusHandle, window: &mut Window, cx: &mut Context<V>) -> Self
    {
        let pending = Rc::new(Cell::new(false));
        let request = pending.clone();
        let watch = cx.on_focus(&focus, window, move |_, _, cx|
        {
            request.set(true);
            cx.notify();
        });
        Self { focus, pending, previous: Rc::default(), _watch: watch }
    }

    /// @brief 초점은 같아도 결과 문구가 길어지면 표시 범위를 다시 계산한다.
    pub(super) fn request(&self)
    {
        self.pending.set(true);
    }

    /// @brief 최초 배치와 초점 진입을 직접 확인하고 사용자가 수동으로 스크롤한 경우 위치를 유지한다.
    pub(super) fn track(&self, scroll: &ScrollHandle, child: impl IntoElement) -> Div
    {
        self.track_edge(scroll, child, false)
    }

    /// @brief 긴 표 아래의 입력과 직전 기록을 함께 읽을 때 마지막 줄을 기준으로 맞춘다.
    pub(super) fn track_from_end(&self, scroll: &ScrollHandle, child: impl IntoElement) -> Div
    {
        self.track_edge(scroll, child, true)
    }

    fn track_edge(&self, scroll: &ScrollHandle, child: impl IntoElement, from_end: bool) -> Div
    {
        let pending = self.pending.clone();
        let previous = self.previous.clone();
        let focus = self.focus.clone();
        let scroll = scroll.clone();
        div().min_w_0().child(child).on_children_prepainted(move |bounds, window, _|
        {
            if !focus.is_focused(window)
            {
                previous.set(None);
                return;
            }
            let Some(item) = bounds.first() else
            {
                return;
            };
            let area = scroll.bounds();
            let changed = previous.replace(Some(area.size)) != Some(area.size);
            if !pending.replace(false) && !changed
            {
                return;
            }
            let delta = if from_end
            {
                -shift(-area.bottom(), -area.top(), -item.bottom(), -item.top())
            }
            else
            {
                shift(area.top(), area.bottom(), item.top(), item.bottom())
            };
            if delta != px(0.)
            {
                let mut offset = scroll.offset();
                offset.y += delta;
                scroll.set_offset(offset);
                window.on_next_frame(|window, _| window.refresh());
            }
        })
    }
}

/// @brief 긴 항목은 첫 줄을 보이며 일반 단추는 초점 테두리까지 본문 안에 맞춘다.
fn shift(top: Pixels, bottom: Pixels, start: Pixels, end: Pixels) -> Pixels
{
    let margin = px(3.);
    if start < top || end - start > bottom - top
    {
        return top - start + margin;
    }
    if end > bottom
    {
        return bottom - end - margin;
    }
    px(0.)
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 하단 안내가 커진 경우와 위쪽으로 돌아가는 경우를 가려지지 않은 단추와 구별한다.
    #[test]
    fn focused_rows_fit_between_the_header_and_status()
    {
        let delta = |start, end| shift(px(20.), px(200.), px(start), px(end));
        assert_eq!(delta(120., 180.), px(0.));
        assert_eq!(delta(150., 210.), px(-13.));
        assert_eq!(delta(10., 65.), px(13.));
        assert_eq!(delta(55., 260.), px(-32.));
        let trailing = |start: f32, end: f32| -shift(px(-200.), px(-20.), px(-end), px(-start));
        assert_eq!(trailing(55., 260.), px(-63.));
        assert_eq!(trailing(-80., 120.), px(77.));
        assert_eq!(trailing(26., 160.), px(0.));
    }
}

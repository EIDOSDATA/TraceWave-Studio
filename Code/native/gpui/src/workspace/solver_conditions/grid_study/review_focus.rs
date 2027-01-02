//! @brief 작은 창의 방사 계획이 확인·저장 단추와 함께 들어갈 때만 두 영역을 묶어 노출한다.

use super::Workspace;
use crate::workspace::focus_reveal;
use gpui::{App, Bounds, Context, Div, FocusHandle, Pixels, ScrollAnchor, ScrollHandle, Size, Subscription, Window, px};
use std::cell::Cell;
use std::rc::Rc;

type Rect = Bounds<Pixels>;

/// @brief 검사 중 단추와 검사 완료 후의 계획표가 서로 다른 스크롤 요청을 남기지 않게 한다.
#[derive(Clone, Copy, Default, PartialEq)]
enum Layout
{
    #[default]
    Separate,
    Commands,
    Together,
}

fn layout(compact: bool, ready: bool) -> Layout
{
    match (compact, ready)
    {
        (false, _) => Layout::Separate,
        (true, false) => Layout::Commands,
        (true, true) => Layout::Together,
    }
}

/// @brief 여러 격자 수준으로 계획이 길어지면 현재 키보드 조작 위치를 우선한다.
fn region(plan: Rect, actions: Rect, height: Pixels, reading: bool) -> Rect
{
    let both = plan.union(&actions);
    if both.size.height + px(12.) <= height
    {
        both
    }
    else if reading
    {
        plan
    }
    else
    {
        actions
    }
}

/// @brief 새 계획과 초점 진입, 본문 크기 변경만 추적해 사용자가 이동한 위치를 유지한다.
#[derive(Clone)]
pub(super) struct ReviewFocus
{
    scroll: ScrollHandle,
    layout: Rc<Cell<Layout>>,
    shown: Rc<Cell<Option<Size<Pixels>>>>,
}

impl ReviewFocus
{
    pub(super) fn new(scroll: &ScrollHandle) -> Self
    {
        Self { scroll: scroll.clone(), layout: Rc::default(), shown: Rc::default() }
    }

    pub(super) fn set_layout(&self, compact: bool, ready: bool)
    {
        let next = layout(compact, ready);
        if self.layout.replace(next) != next
        {
            self.shown.set(None);
        }
    }

    /// @brief 일반 화면의 기존 스크롤 기준과 좁은 창의 실측 범위를 동시에 적용하지 않는다.
    pub(super) fn request(&self, anchor: &ScrollAnchor, window: &mut Window, cx: &mut App)
    {
        self.shown.set(None);
        if self.layout.get() == Layout::Separate
        {
            anchor.scroll_to(window, cx);
        }
    }

    pub(super) fn observe(&self, handle: &FocusHandle, anchor: &ScrollAnchor, window: &mut Window,
        cx: &mut Context<Workspace>) -> Subscription
    {
        let anchor = anchor.clone();
        let review = self.clone();
        cx.on_focus(handle, window, move |_, window, cx|
        {
            review.request(&anchor, window, cx);
            window.on_next_frame(|window, _| window.refresh());
            cx.notify();
        })
    }

    /// @brief 초점을 옮기지 않고 이미 검증된 계획의 실제 높이와 명령 행의 경계를 사용한다.
    pub(super) fn track(&self, panel: Div, plan: FocusHandle, actions: [FocusHandle; 3]) -> Div
    {
        let review = self.clone();
        panel.on_children_prepainted(move |bounds, window, _|
        {
            let reading = plan.is_focused(window);
            if !reading && !actions.iter().any(|handle| handle.is_focused(window))
            {
                return;
            }
            let size = review.scroll.bounds().size;
            let target = match bounds.as_slice()
            {
                [table, bar] => region(*table, *bar, size.height, reading),
                [bar] => *bar,
                _ => return,
            };
            if review.shown.replace(Some(size)) != Some(size)
            {
                focus_reveal::reveal(&review.scroll, target, window);
            }
        })
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use gpui::{point, size};

    /// @brief 확인에 초점이 남아 있어도 검사 완료 시 표와 단추를 다시 측정한다.
    #[test]
    fn pending_check_and_ready_plan_do_not_queue_a_separate_anchor()
    {
        assert!(layout(true, false) == Layout::Commands);
        assert!(layout(true, true) == Layout::Together);
        assert!(layout(false, false) == Layout::Separate);
        assert!(layout(false, true) == Layout::Separate);
    }

    /// @brief 밖으로 걸친 표의 테두리까지 포함해 위아래 여백이 들어가는지 검사한다.
    #[test]
    fn plan_and_commands_are_revealed_together_when_they_fit()
    {
        let plan = Bounds::new(point(px(20.), px(-1.)), size(px(652.), px(265.)));
        let bar = Bounds::new(point(px(20.), px(269.)), size(px(652.), px(38.)));
        for reading in [false, true]
        {
            assert_eq!(region(plan, bar, px(336.), reading), plan.union(&bar));
            assert_eq!(region(plan, bar, px(320.), reading), plan.union(&bar));
        }
        assert_eq!(region(plan, bar, px(319.), true), plan);
        assert_eq!(region(plan, bar, px(319.), false), bar);
    }
}

//! @brief 설정 창의 스크롤을 사용해 검색·범위·명령·수정과 복원 초점을 순서대로 노출한다.

use std::cell::Cell;
use std::rc::Rc;
use gpui::{
    AccessibleAction, Context, Div, Entity, FocusHandle, IntoElement, ScrollHandle, Stateful,
    Subscription, Window, div, prelude::*,
};

use super::{Command, PreferencesView, search::Scope};
use crate::note::Note;

pub(super) const SEARCH: isize = 10;
pub(super) const SCOPE: isize = 11;
pub(super) const COMMAND: isize = 15;
pub(super) const CAPTURE: isize = 21;
pub(super) const RESTORE: isize = 22;
pub(super) const HINTS: isize = 23;

struct Target
{
    focus: FocusHandle,
    pending: Rc<Cell<bool>>,
    _watch: Subscription,
}

pub(in crate::preferences) struct Controls
{
    pub(super) scope: Scope,
    pub(super) conflict: Option<(Command, Command)>,
    scroll: ScrollHandle,
    targets: Vec<Target>,
    _blur: Subscription,
}

impl Controls
{
    /// @brief 검색 입력은 기존 IME 핸들을 재사용하고 필터링 뒤에도 명령별 순서를 유지한다.
    pub(in crate::preferences) fn new(
        scroll: &ScrollHandle, query: &Entity<Note>, window: &mut Window, cx: &mut Context<PreferencesView>,
    ) -> Self
    {
        let targets = (SEARCH..=HINTS).map(|index|
        {
            let focus = if index == SEARCH
            {
                query.read(cx).focus.clone()
            }
            else
            {
                cx.focus_handle().tab_index(index).tab_stop(true)
            };
            let pending = Rc::new(Cell::new(false));
            let request = pending.clone();
            let watch = cx.on_focus(&focus, window, move |_, _, cx|
            {
                request.set(true);
                cx.notify();
            });
            Target { focus, pending, _watch: watch }
        }).collect::<Vec<_>>();
        let blur = cx.on_blur(&targets[(CAPTURE - SEARCH) as usize].focus, window, |view, _, cx|
        {
            if view.capturing_shortcut
            {
                view.capturing_shortcut = false;
                cx.notify();
            }
        });
        Self { scope: Scope::All, conflict: None, scroll: scroll.clone(), targets, _blur: blur }
    }

    /// @brief 충돌한 제안은 저장 가능한 초안과 별개이다.
    pub(in crate::preferences) fn clear_conflict(&mut self)
    {
        self.conflict = None;
    }

    /// @brief 다른 입력란과 다른 창의 키는 단축키 제안으로 받지 않는다.
    pub(in crate::preferences) fn capturing(&self, window: &Window) -> bool
    {
        self.target(CAPTURE).focus.is_focused(window)
    }

    /// @brief 충돌 문구가 본문 높이를 줄이면 같은 단추에 초점이 남아 있어도 다시 노출한다.
    pub(super) fn focus_capture(&self, window: &mut Window, cx: &mut Context<PreferencesView>)
    {
        let capture = self.target(CAPTURE);
        capture.pending.set(true);
        capture.focus.focus(window, cx);
    }

    fn target(&self, index: isize) -> &Target
    {
        &self.targets[(index - SEARCH) as usize]
    }

    /// @brief 포인터와 키보드, UI Automation 실행을 하나의 처리기로 연결한다.
    pub(super) fn command(
        &self, index: isize, button: Stateful<Div>, cx: &mut Context<PreferencesView>,
        action: impl Fn(&mut PreferencesView, &mut Window, &mut Context<PreferencesView>) + 'static,
    ) -> Div
    {
        let handle = self.target(index).focus.clone();
        let invoke = Rc::new(cx.listener(move |view, _: &(), window, cx|
        {
            handle.focus(window, cx);
            action(view, window, cx);
        }));
        let click = invoke.clone();
        self.track(index, button.track_focus(&self.target(index).focus)
            .on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| invoke(&(), window, cx)))
    }

    /// @brief 탭 전환 때만 유효한 위치를 재계산하고 수동 스크롤은 방해하지 않는다.
    pub(super) fn track(&self, index: isize, child: impl IntoElement) -> Div
    {
        let target = self.target(index);
        let pending = target.pending.clone();
        let focus = target.focus.clone();
        let scroll = self.scroll.clone();
        div().min_w_0().child(child).on_children_prepainted(move |bounds, window, _|
        {
            if !pending.replace(false) || !focus.is_focused(window)
            {
                return;
            }
            let Some(item) = bounds.first() else
            {
                return;
            };
            let area = scroll.bounds();
            let delta = if item.top() < area.top()
            {
                area.top() - item.top()
            }
            else if item.bottom() > area.bottom()
            {
                area.bottom() - item.bottom()
            }
            else
            {
                return;
            };
            let mut offset = scroll.offset();
            offset.y += delta;
            scroll.set_offset(offset);
            window.on_next_frame(|window, _| window.refresh());
        })
    }
}

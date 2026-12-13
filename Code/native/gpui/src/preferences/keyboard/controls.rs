//! @brief 설정 창의 스크롤을 사용해 검색·범위·명령·수정과 복원 초점을 순서대로 노출한다.

use crate::preferences::reveal::Target;
use std::rc::Rc;
use gpui::{
    AccessibleAction, Context, Div, Entity, IntoElement, ScrollHandle, Stateful,
    Subscription, Window, prelude::*,
};

use super::{Command, PreferencesView, search::Scope};
use crate::note::Note;

pub(super) const SEARCH: isize = 10;
pub(super) const SCOPE: isize = 11;
pub(super) const COMMAND: isize = 15;
pub(super) const CAPTURE: isize = 21;
pub(super) const RESTORE: isize = 22;
pub(super) const HINTS: isize = 23;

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
            Target::new(focus, window, cx)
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
        capture.request();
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

    /// @brief 표시 탭과 같은 방식으로 현재 입력과 명령의 표시 범위를 계산한다.
    pub(super) fn track(&self, index: isize, child: impl IntoElement) -> Div
    {
        self.target(index).track(&self.scroll, child)
    }
}

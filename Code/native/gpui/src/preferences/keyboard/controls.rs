//! @brief 설정 창의 스크롤을 사용해 검색·범위·명령·수정과 복원 초점을 순서대로 노출한다.

use crate::preferences::reveal::Target;
use gpui::{
    Context, Div, Entity, IntoElement, ScrollHandle, Stateful,
    Subscription, Window, prelude::*,
};

use super::{PreferencesView, Section, feedback::Rejection, search::{Query, Scope}};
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
    pub(in crate::preferences) rejection: Option<Rejection>,
    query: Query,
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
                view.stop_capture();
                cx.notify();
            }
        });
        Self { scope: Scope::All, rejection: None, query: Query::default(), scroll: scroll.clone(), targets, _blur: blur }
    }

    /// @brief 충돌한 제안은 저장 가능한 초안과 별개이다.
    pub(in crate::preferences) fn clear_conflict(&mut self)
    {
        self.rejection = None;
    }

    /// @brief 조합 시작과 종료도 변경으로 보되 초점과 커서 이동은 무시한다.
    pub(in crate::preferences) fn query_changed(&mut self, note: &Note) -> bool
    {
        self.query.update(note.value(), note.committed_value().is_none())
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

    /// @brief 표시 탭과 같은 방식으로 현재 입력과 명령의 표시 범위를 계산한다.
    pub(super) fn track(&self, index: isize, child: impl IntoElement) -> Div
    {
        self.target(index).track(&self.scroll, child)
    }
}

impl PreferencesView
{
    /// @brief 선택과 검색이 끝난 뒤 이전 단추의 실행과 초점 이동을 함께 막는다.
    pub(super) fn key_action(
        &self, id: &'static str, index: isize, button: Stateful<Div>, cx: &mut Context<Self>,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Div
    {
        let handle = self.keyboard.target(index).focus.clone();
        let button = button.track_focus(&handle);
        self.keyboard.track(index, self.commands.bind(id, button, cx, move |view, window, cx|
        {
            if view.section == Section::Keyboard
            {
                view.reset_key_input();
                handle.focus(window, cx);
                action(view, window, cx);
            }
        }))
    }

    /// @brief 현재 초안과 저장 오류를 보존하면서 키 입력 대기와 이전 제안만 해제한다.
    pub(in crate::preferences) fn reset_key_input(&mut self)
    {
        self.commands.invalidate();
        self.capturing_shortcut = false;
        self.keyboard.clear_conflict();
    }

    /// @brief 대기 상태를 벗어날 때만 현재 명령을 만료시킨다.
    pub(in crate::preferences) fn stop_capture(&mut self)
    {
        if self.capturing_shortcut
        {
            self.reset_key_input();
        }
    }
}

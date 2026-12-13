//! @brief 경로 편집과 진단 기록에서 같은 스크롤·포인터·접근성 실행 경로를 사용한다.

use super::{EnvironmentView, layout::Palette};
use crate::workspace::control_frame_base;
use gpui::{AccessibleAction, Context, Div, FocusHandle, ScrollAnchor, ScrollHandle, Stateful, Subscription,
    Window, prelude::*, rgb};
use std::rc::Rc;

pub(super) struct Target
{
    pub(super) focus: FocusHandle,
    pub(super) anchor: ScrollAnchor,
    _watch: Subscription,
}

impl Target
{
    /// @brief 고정 명령에 가려진 단추는 각 목록에 연결한 스크롤 영역 안으로 옮긴다.
    pub(super) fn new(order: isize, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<EnvironmentView>) -> Self
    {
        let focus = cx.focus_handle().tab_index(order).tab_stop(true);
        let anchor = ScrollAnchor::for_handle(scroll.clone());
        let position = anchor.clone();
        let watch = cx.on_focus(&focus, window, move |_, window, cx|
        {
            position.scroll_to(window, cx);
            window.on_next_frame(|window, _| window.refresh());
            cx.notify();
        });
        Self { focus, anchor, _watch: watch }
    }

    /// @brief 실제 단추가 있는 위치를 접근성과 키보드 탐색에 함께 사용한다.
    pub(super) fn track(&self, button: Stateful<Div>) -> Stateful<Div>
    {
        button.track_focus(&self.focus).anchor_scroll(Some(self.anchor.clone()))
    }
}

/// @brief 마우스와 화면 읽기 도구의 실행을 동일한 검증 경로로 보낸다.
pub(super) fn activate(
    button: Stateful<Div>, cx: &mut Context<EnvironmentView>,
    run: impl Fn(&mut EnvironmentView, &mut Window, &mut Context<EnvironmentView>) + 'static,
) -> Stateful<Div>
{
    let activate = Rc::new(cx.listener(move |view, _: &(), window, cx| run(view, window, cx)));
    let click = activate.clone();
    button.on_click(move |_, window, cx| click(&(), window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
}

/// @brief 공용 동작의 대비 색과 초점 밑줄을 유지한다.
pub(super) fn command(
    id: String, title: &'static str, order: isize, palette: Palette, cx: &mut Context<EnvironmentView>,
    run: impl Fn(&mut EnvironmentView, &mut Window, &mut Context<EnvironmentView>) + 'static,
) -> Stateful<Div>
{
    let button = control_frame_base(id, title, order).child(title).text_sm().px_2().py_1()
        .bg(rgb(palette.paper)).text_color(rgb(palette.ink)).border_2().border_color(rgb(palette.line))
        .hover(|style| style.underline())
        .focus(move |style| style.bg(rgb(palette.highlight)).text_color(rgb(palette.highlight_ink)).underline());
    activate(button, cx, run)
}

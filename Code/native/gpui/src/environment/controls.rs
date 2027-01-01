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
        Self::with_anchor(order, ScrollAnchor::for_handle(scroll.clone()), window, cx)
    }

    /// @brief 서로 다른 단추로 Tab 이동 시 같은 경로를 계속 표시할 수 있도록 기준 위치를 공유한다.
    pub(super) fn with_anchor(
        order: isize, anchor: ScrollAnchor, window: &mut Window, cx: &mut Context<EnvironmentView>,
    ) -> Self
    {
        let focus = cx.focus_handle().tab_index(order).tab_stop(true);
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
        self.track_choice(button, true)
    }

    /// @brief 선택 목록에서는 현재 항목만 Tab으로 방문하고 다른 항목은 방향키로 이동한다.
    pub(super) fn track_choice(&self, button: Stateful<Div>, selected: bool) -> Stateful<Div>
    {
        button.track_focus(&self.focus.clone().tab_stop(selected)).anchor_scroll(Some(self.anchor.clone()))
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

impl EnvironmentView
{
    /// @brief 접근성 ID는 유지하되 탭·후보·진단 선택이 달라진 뒤에는 이전 단추를 실행하지 않는다.
    pub(super) fn bound_command(
        &self, id: String, title: &'static str, order: isize, palette: Palette, cx: &mut Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div>
    {
        let generation = self.probe.generation();
        let button = control_frame_base(format!("{id}-{generation}"), title, order)
            .accessibility_id(id).child(title).text_sm().px_2().py_1()
            .bg(rgb(palette.paper)).text_color(rgb(palette.ink)).border_2().border_color(rgb(palette.line))
            .hover(|style| style.underline())
            .focus(move |style| style.bg(rgb(palette.highlight)).text_color(rgb(palette.highlight_ink)).underline());
        activate(button, cx, move |view, window, cx|
        {
            if view.probe.generation() == generation && !view.diagnosis.saving
            {
                run(view, window, cx);
            }
        })
    }
}

//! @brief 경로 선택과 자동 검색 복원을 실제 창과 접근성 명령에서 같은 동작으로 처리한다.

use super::{EnvironmentView, Section, Worker};
use crate::environment::layout::Palette;
use crate::workspace::control_frame_base;
use gpui::{AccessibleAction, Context, Div, FocusHandle, PathPromptOptions, ScrollAnchor, ScrollHandle,
    Stateful, Subscription, Window, prelude::*, rgb};
use std::path::PathBuf;
use std::rc::Rc;

pub(super) struct Target
{
    focus: FocusHandle,
    anchor: ScrollAnchor,
    _watch: Subscription,
}

impl Target
{
    /// @brief 좁은 창에서 두 번째 실행 파일 단추도 고정 명령에 가려지지 않게 한다.
    pub(super) fn new(index: usize, scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<EnvironmentView>) -> Self
    {
        let focus = cx.focus_handle().tab_index(6 + index as isize).tab_stop(true);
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

    /// @brief 열의 실행 파일 선택 단추와 자동 검색 단추를 각자의 초점에 연결한다.
    pub(super) fn track(&self, button: Stateful<Div>) -> Stateful<Div>
    {
        button.track_focus(&self.focus).anchor_scroll(Some(self.anchor.clone()))
    }
}

/// @brief 마우스와 화면 읽기 도구의 실행을 동일한 검증 경로로 보낸다.
pub(super) fn command(
    id: String, title: &'static str, order: isize, palette: Palette, cx: &mut Context<EnvironmentView>,
    run: impl Fn(&mut EnvironmentView, &mut Window, &mut Context<EnvironmentView>) + 'static,
) -> Stateful<Div>
{
    let activate = Rc::new(cx.listener(move |view, _: &(), window, cx| run(view, window, cx)));
    let click = activate.clone();
    control_frame_base(id, title, order).child(title).text_sm().px_2().py_1()
        .bg(rgb(palette.paper)).text_color(rgb(palette.ink)).border_2().border_color(rgb(palette.line))
        .hover(|style| style.underline())
        .focus(move |style| style.bg(rgb(palette.highlight)).text_color(rgb(palette.highlight_ink)).underline())
        .on_click(move |_, window, cx| click(&(), window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
}

impl EnvironmentView
{
    /// @brief 미적용 선택을 바꾸면 이전 후보의 연결 응답으로 저장할 수 없게 한다.
    pub(super) fn change_worker(&mut self, worker: Worker, path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.section != Section::Paths || self.runtime.saved.is_none() || self.runtime.busy()
            || self.checking || self.diagnosis.saving
        {
            return;
        }
        match worker
        {
            Worker::Cad => self.runtime.draft.cad = path,
            Worker::OpenEms => self.runtime.draft.openems = path,
        }
        self.runtime.invalidate();
        self.runtime.controls[worker as usize * 2].focus.focus(window, cx);
        cx.notify();
    }

    /// @brief Windows 파일 선택에서 취소한 경우 이전 후보와 검사 결과를 그대로 유지한다.
    pub(super) fn choose_worker(&mut self, worker: Worker, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.section != Section::Paths || self.runtime.saved.is_none() || self.runtime.busy()
            || self.checking || self.diagnosis.saving
        {
            return;
        }
        self.runtime.choosing = true;
        let prompt = match worker
        {
            Worker::Cad => "OCCT 작업자 실행 파일 선택",
            Worker::OpenEms => "openEMS 실행 파일 선택",
        };
        let chooser = cx.prompt_for_paths(PathPromptOptions
        {
            files: true, directories: false, multiple: false, prompt: Some(prompt.into()),
        });
        cx.spawn_in(window, async move |entity, cx|
        {
            let chosen = match chooser.await
            {
                Ok(Ok(paths)) => Ok(paths.and_then(|paths| paths.into_iter().next())),
                Ok(Err(error)) => Err(error.to_string()),
                Err(_) => Ok(None),
            };
            let _ = cx.update(|window, cx|
            {
                let _ = entity.update(cx, |view, cx|
                {
                    view.runtime.choosing = false;
                    if view.section != Section::Paths
                    {
                        cx.notify();
                        return;
                    }
                    match chosen
                    {
                        Ok(Some(path)) => view.change_worker(worker, Some(path), window, cx),
                        Ok(None) => {}
                        Err(error) => view.runtime.notice = Some((error, true)),
                    }
                    let target = &view.runtime.controls[worker as usize * 2];
                    target.focus.focus(window, cx);
                    let anchor = target.anchor.clone();
                    let focus = target.focus.clone();
                    cx.on_next_frame(window, move |_, window, cx|
                    {
                        if focus.is_focused(window)
                        {
                            anchor.scroll_to(window, cx);
                            window.on_next_frame(|window, _| window.refresh());
                        }
                    });
                    cx.notify();
                });
            });
        }).detach();
        cx.notify();
    }
}

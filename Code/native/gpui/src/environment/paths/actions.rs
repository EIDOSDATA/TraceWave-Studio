//! @brief 경로 선택과 자동 검색 복원을 실제 창과 접근성 명령에서 같은 동작으로 처리한다.

use super::{EnvironmentView, Section, Worker};
pub(super) use crate::environment::controls::Target;
use crate::environment::{controls, layout::Palette};
use gpui::{Context, Div, PathPromptOptions, Stateful, Window, prelude::*};
use std::path::PathBuf;

impl EnvironmentView
{
    /// @brief 접근성 이름은 유지하되 이전 탭이나 다른 후보에서 받은 저장·취소·선택 요청은 실행하지 않는다.
    pub(super) fn path_command(
        &self, id: String, title: &'static str, order: isize, palette: Palette, cx: &mut Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div>
    {
        let generation = self.probe.generation();
        controls::command(format!("{id}-{generation}"), title, order, palette, cx, move |view, window, cx|
        {
            if view.can_close() && view.probe.generation() == generation
            {
                run(view, window, cx);
            }
        }).accessibility_id(id)
    }

    /// @brief 미적용 선택을 바꾸면 이전 후보의 연결 응답으로 저장할 수 없게 한다.
    pub(super) fn change_worker(&mut self, worker: Worker, path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.section != Section::Paths || self.runtime.saved.is_none() || !self.can_close()
        {
            return;
        }
        match worker
        {
            Worker::Cad => self.runtime.draft.cad = path,
            Worker::OpenEms => self.runtime.draft.openems = path,
        }
        self.probe.invalidate();
        self.runtime.invalidate();
        self.runtime.controls[worker as usize * 2].focus.focus(window, cx);
        cx.notify();
    }

    /// @brief Windows 파일 선택에서 취소한 경우 이전 후보와 검사 결과를 그대로 유지한다.
    pub(super) fn choose_worker(&mut self, worker: Worker, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.section != Section::Paths || self.runtime.saved.is_none() || !self.can_close()
        {
            return;
        }
        self.probe.invalidate();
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

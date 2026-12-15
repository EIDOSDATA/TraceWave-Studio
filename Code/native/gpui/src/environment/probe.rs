//! @brief 연결 검사 단추가 표시한 대상과 실제 호출한 작업자 경로를 같은 요청으로 유지한다.

use super::{Context, DesktopRuntimePaths, EnvironmentView, Outcome, Scope, Window, controls, layout::Palette};
use crate::workspace::control_frame_base;
use gpui::{Div, Stateful, div, prelude::*, rgb};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use uuid::Uuid;

/// @brief 후보는 명시 선택과 자동 검색까지 마친 결과를 모두 대조한다.
#[derive(PartialEq, Eq)]
struct Request
{
    generation: Uuid,
    selection: Option<DesktopRuntimePaths>,
    effective: DesktopRuntimePaths,
}

impl Request
{
    /// @brief 후보가 적용 파일과 같아도 후보 검사로 기록한다.
    fn outcome(&self) -> Outcome
    {
        if self.selection.is_some()
        {
            Outcome::Candidate
        }
        else
        {
            Outcome::Active
        }
    }
}

/// @brief 다음 명령의 수명과 이미 시작한 검사의 범위는 탭 전환 시 서로 다르게 처리한다.
pub(super) struct Probe
{
    generation: Uuid,
    pub(super) running: Option<Scope>,
    changed: Arc<AtomicBool>,
}

impl Probe
{
    /// @brief 새 창에서 이전 검사 명령의 식별자를 재사용하지 않는다.
    pub(super) fn new() -> Self
    {
        Self { generation: Uuid::new_v4(), running: None, changed: Arc::default() }
    }

    /// @brief 같은 탭이나 같은 파일로 돌아와도 전에 발급한 명령을 받지 않는다.
    pub(super) fn invalidate(&mut self)
    {
        self.generation = Uuid::new_v4();
    }

    /// @brief 경로 편집 명령과 연결 검사가 같은 화면 전환에서 만료되도록 한다.
    pub(super) fn generation(&self) -> Uuid
    {
        self.generation
    }

    /// @brief 탭 이동과 구분해 검사 중 해당 경로가 한 번이라도 바뀌면 기록만 허용한다.
    pub(super) fn observe_paths(&mut self, active: bool, candidate: bool)
    {
        if active || candidate
        {
            self.invalidate();
        }
        let changed = match self.running
        {
            Some(Scope::Active) => active,
            Some(Scope::Candidate | Scope::Save) => candidate,
            None => false,
        };
        if changed
        {
            self.changed.store(true, Ordering::Release);
        }
    }

    /// @brief 탭이나 이력 선택과 관계없이 현재 요청의 경로가 유지됐는지 확인한다.
    pub(super) fn changed(&self) -> bool
    {
        self.changed.load(Ordering::Acquire)
    }

    /// @brief 표시 시점과 실행 직전에 같은 방식으로 실제 파일을 정한다.
    fn request(&self, effective: &DesktopRuntimePaths, selection: Option<&DesktopRuntimePaths>) -> Request
    {
        Request { generation: self.generation, selection: selection.cloned(), effective: effective.clone() }
    }

    /// @brief 표시한 명령 한 건만 소비하고 진행 중 탭을 바꿔도 원래 검사 범위를 보존한다.
    fn begin(&mut self, displayed: &Request, current: &Request) -> bool
    {
        if self.running.is_some() || displayed != current || displayed.generation != self.generation
        {
            return false;
        }
        self.changed.store(false, Ordering::Release);
        self.running = Some(displayed.outcome().scope());
        self.invalidate();
        true
    }

    /// @brief 저장에 사용한 후보를 재검사하는 동안에도 검사 대상과 진행 표시를 일치시킨다.
    pub(super) fn begin_save(&mut self) -> Arc<AtomicBool>
    {
        self.changed.store(false, Ordering::Release);
        self.running = Some(Scope::Save);
        self.invalidate();
        self.changed.clone()
    }

    /// @brief 검사 도중 표시한 상태와 다음에 누를 수 있는 단추를 분리한다.
    pub(super) fn finish(&mut self)
    {
        self.running = None;
        self.invalidate();
    }
}

impl EnvironmentView
{
    /// @brief 경로 편집 탭의 미저장 선택에만 후보 검사를 제공한다.
    fn probe_request(&self) -> Request
    {
        if self.candidate()
        {
            self.probe.request(&self.runtime.preview, Some(&self.runtime.draft))
        }
        else
        {
            self.probe.request(&self.paths, None)
        }
    }

    /// @brief 대기 중에만 실행 동작을 제공하고 진행 중에는 호출 당시 대상을 표시한다.
    pub(super) fn check_button(&self, palette: Palette, cx: &mut Context<Self>) -> Stateful<Div>
    {
        let request = self.probe_request();
        let label = match self.probe.running
        {
            Some(scope) => format!("{} 중", scope.caption()),
            None => request.outcome().scope().caption().to_owned(),
        };
        let button = control_frame_base("environment-check", label.clone(), 1)
            .track_focus(&self.check_focus).px_3().py_2().border_2().border_color(rgb(palette.highlight))
            .bg(rgb(palette.highlight)).text_color(rgb(palette.highlight_ink))
            .focus(move |style| style.underline().border_color(rgb(palette.ink)))
            .child(label);
        let button = if self.can_close()
        {
            controls::activate(button.hover(|style| style.underline()), cx,
                move |view, window, cx| view.check(&request, window, cx))
        }
        else
        {
            button.cursor_default().bg(rgb(palette.header)).text_color(rgb(palette.ink))
        };
        div().id(format!("environment-probe-{}", self.probe.generation)).flex_none().child(button)
    }

    /// @brief 두 작업자의 조회는 배경에서 수행하고 현재 탭과 관계없이 요청한 경로에 응답을 연결한다.
    fn check(&mut self, request: &Request, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.refresh_paths()
        {
            cx.notify();
            return;
        }
        let current = self.probe_request();
        if !self.can_close() || !self.probe.begin(request, &current)
        {
            return;
        }
        let outcome = request.outcome();
        let paths = request.effective.clone();
        if matches!(outcome, Outcome::Candidate)
        {
            self.runtime.invalidate();
        }
        self.check_focus.focus(window, cx);
        self.body_scroll.set_offset(Default::default());
        cx.spawn(async move |entity, cx|
        {
            let (paths, checked) = cx.background_executor().spawn(async move
            {
                let checked = paths.check();
                (paths, checked)
            }).await;
            let _ = entity.update(cx, |view, cx|
            {
                view.refresh_paths();
                view.record(paths, checked, outcome);
                view.probe.finish();
                cx.notify();
            });
        }).detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests;

//! @brief 원문과 보존 결과의 초점을 관리하고 이전 화면에서 지연된 명령은 무시한다.

use super::{Evidence, FocusTarget, Project, TargetSection, Workspace, results};
use gpui::{AccessibleAction, Context, Div, FocusHandle, Stateful, Window, prelude::*};
use std::rc::Rc;

pub(super) struct Controls
{
    pub(super) targets: Vec<FocusTarget>,
    pub(super) sources: FocusTarget,
    pub(super) links: Vec<FocusTarget>,
    pub(super) changes: [FocusTarget; 2],
    pub(super) sample_pages: [FocusTarget; 2],
    pub(super) scopes: [FocusTarget; 2],
    pub(super) entries: [FocusTarget; 2],
    pub(super) pages: [FocusTarget; 2],
}

impl Controls
{
    /// @brief 선택 목록과 원문은 실제 개수만큼만 등록한다.
    pub(super) fn new(count: usize, links: usize, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let mut target = |order| FocusTarget::new(order, window, cx);
        let first = 112 + links as isize;
        Self
        {
            targets: (0..count).map(|index| target(70 + index as isize)).collect(),
            sources: target(111),
            links: (0..links).map(|index| target(112 + index as isize)).collect(),
            changes: [target(first), target(first + 1)],
            sample_pages: [target(first + 2), target(first + 3)],
            scopes: [target(first + 4), target(first + 5)],
            entries: [target(first + 6), target(first + 7)],
            pages: [target(first + 8), target(first + 9)],
        }
    }
}

/// @brief 한쪽 끝에서 이동 단추가 사라질 때 반대쪽으로 초점을 넘긴다.
pub(super) fn step_focus(pair: &[FocusTarget; 2], next: bool, position: usize, count: usize) -> FocusHandle
{
    step_target(pair, next, position, count).handle()
}

/// @brief 같은 방향의 단추에 초점이 머무는 중간 쪽에서도 새 변경의 시작 위치를 찾는다.
pub(super) fn step_target(pair: &[FocusTarget; 2], next: bool, position: usize, count: usize) -> &FocusTarget
{
    let forward = position == 0 || (next && position + 1 < count);
    &pair[usize::from(forward)]
}

/// @brief 포인터와 화면 읽기 도구의 실행에서 동일한 개정 보호와 초점을 사용한다.
pub(super) fn command(
    button: Stateful<Div>, origin: &Evidence, cx: &mut Context<Workspace>,
    action: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) -> Option<FocusHandle> + 'static,
) -> Stateful<Div>
{
    let generation = origin.generation;
    let (target, head, saved) = (origin.target, origin.head, origin.saved);
    let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx|
    {
        if workspace.project.head() != head || workspace.project.saved_revision() != saved
            || workspace.target_band.as_ref().is_none_or(|band|
            {
                band.has_draft() || band.section != TargetSection::History || band.selected() != Some(target)
                    || band.evidence.as_ref().is_none_or(|view| view.generation != generation)
            })
        {
            return;
        }
        if let Some(handle) = action(workspace, window, cx)
        {
            handle.focus(window, cx);
        }
        cx.notify();
    }));
    let click = activate.clone();
    button.on_click(move |_, window, cx| click(&(), window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
}

impl Evidence
{
    /// @brief 조회 대상을 바꿀 때마다 보존한 원본 식별자와 현재 선택을 다시 확인한다.
    pub(super) fn select_result(&mut self, project: &Project, change: results::Change) -> Option<FocusHandle>
    {
        self.generation = super::Uuid::new_v4();
        self.result.change(project, self.target, self.saved, change);
        let focus = match change
        {
            results::Change::Source(network) => self.focus.scopes[usize::from(network)].handle(),
            results::Change::Entry(next) =>
            {
                step_focus(&self.focus.entries, next, self.result.index, self.result.count)
            }
            results::Change::Page(next) =>
            {
                let (position, count) = self.result.pages()?;
                step_focus(&self.focus.pages, next, position, count)
            }
        };
        Some(focus)
    }
}

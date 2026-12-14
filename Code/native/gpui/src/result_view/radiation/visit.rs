//! @brief 편파 표에서 본 원본과 방향이 달라지면 이전 표본과 이동 단추의 요청을 만료한다.

use super::{FocusHandle, Project, ResultView, Workspace};
use crate::result_view::workbench;
use gpui::{Context, Div, Stateful, Window};
use uuid::Uuid;

/// @brief 같은 각도를 다시 선택해도 떠나기 전 표의 접근성 요소와 구분한다.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Visit(Uuid);

impl Visit
{
    pub(super) fn new() -> Self
    {
        Self(Uuid::new_v4())
    }

    /// @brief 같은 표본에서의 초점 이동은 유지하고 방향 변경 시에만 새 조작 대상으로 바꾼다.
    pub(super) fn select(&mut self, previous: [usize; 2], next: [usize; 2])
    {
        if previous != next
        {
            *self = Self::new();
        }
    }

    /// @brief 공개 자동화 이름은 유지하고 내부 부모 요소의 경로만 바꾼다.
    pub(super) fn id(self) -> String
    {
        format!("radiation-direction-{}", self.0)
    }

    /// @brief 현재 표시된 결과의 주파수와 선택한 직접 표본을 함께 확인한다.
    fn active(self, workspace: &Workspace, window: &Window) -> bool
    {
        let Some((view, _)) = workspace.visible_results() else
        {
            return false;
        };
        let table = &view.radiation;
        table.visit == self && table.current(view) && table.table_focus.handle().is_rendered(window)
    }

    /// @brief 마우스와 접근성 실행 모두 같은 창의 유효한 표에서만 처리한다.
    pub(super) fn invoke(
        self, button: Stateful<Div>, cx: &mut Context<Workspace>,
        handler: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    ) -> Stateful<Div>
    {
        workbench::invoke(button, cx, move |workspace, window, cx|
        {
            if self.active(workspace, window)
            {
                handler(workspace, window, cx);
            }
        })
    }

    /// @brief 방향 선택을 처리한 뒤에만 해당 표본이나 절단면으로 초점을 옮긴다.
    pub(super) fn command(
        self, button: Stateful<Div>, cx: &mut Context<Workspace>,
        handler: impl Fn(&mut ResultView, &Project) -> Option<FocusHandle> + 'static,
    ) -> Stateful<Div>
    {
        self.invoke(button, cx, move |workspace, window, cx|
        {
            if let Some(focus) = workspace.update_results(&handler).flatten()
            {
                focus.focus(window, cx);
            }
            cx.notify();
        })
    }
}

#[cfg(test)]
mod tests
{
    use super::Visit;

    /// @brief 초점만 이동하거나 같은 표본을 선택하면 현재 접근성 경로를 유지한다.
    #[test]
    fn selecting_the_same_sample_preserves_the_visit()
    {
        let mut visit = Visit::new();
        let initial = visit.id();
        visit.select([1, 1], [1, 1]);
        assert_eq!(visit.id(), initial);
    }

    /// @brief 극각과 방위각 모두 이전 선택으로 되돌아와도 지난 명령을 재사용하지 않는다.
    #[test]
    fn returning_to_a_sample_expires_previous_actions()
    {
        for direction in [[2, 1], [1, 0]]
        {
            let mut visit = Visit::new();
            let original = visit;
            visit.select([1, 1], direction);
            let other = visit;
            visit.select(direction, [1, 1]);
            assert!(original != other && other != visit && original != visit);
            assert_ne!(visit.id(), original.id());
        }
    }
}

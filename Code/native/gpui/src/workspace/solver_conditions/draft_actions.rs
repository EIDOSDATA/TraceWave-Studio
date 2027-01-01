//! @brief 조건 편집 명령의 수명을 저장할 개정과 분리하고 열린 편집기에만 조작을 전달한다.

use super::{ConditionsView, Pane, Workspace};
use gpui::{AccessibleAction, Context, Div, FocusHandle, Stateful, Window, prelude::*};
use std::rc::Rc;
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct DraftActions
{
    source: Uuid,
    generation: Uuid,
}

impl DraftActions
{
    pub(super) fn new(source: Uuid) -> Self
    {
        Self { source, generation: Uuid::new_v4() }
    }

    /// @brief 조건 선택과 입력 원문 및 코어 명령 번호는 유지하고 이전 접근성 경로만 폐기한다.
    pub(super) fn renew(&mut self)
    {
        self.generation = Uuid::new_v4();
    }

    pub(super) fn id(self, prefix: &str) -> String
    {
        format!("{prefix}-{}", self.generation)
    }

    fn current(self, selected: Option<Uuid>, active: Self) -> bool
    {
        selected == Some(self.source) && self == active
    }

    /// @brief 닫은 화면에서 늦게 받은 클릭과 접근성 실행은 같은 조건을 다시 선택했어도 무시한다.
    pub(super) fn bind(
        self, button: Stateful<Div>, lookup: fn(&ConditionsView) -> Option<(Self, FocusHandle)>,
        action: fn(&mut Workspace, &mut Window, &mut Context<Workspace>), cx: &mut Context<Workspace>,
    ) -> Stateful<Div>
    {
        let activate = Rc::new(cx.listener(move |view, _: &(), window, cx|
        {
            if view.pane == Pane::Conditions && !view.has_input_review()
                && let Some(conditions) = &view.conditions
                && conditions.pending.is_none()
                && let Some((active, focus)) = lookup(conditions)
                && self.current(conditions.selected, active) && focus.is_rendered(window)
            {
                action(view, window, cx);
            }
        }));
        let click = activate.clone();
        button.on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 같은 조건을 유지해도 이탈 확인과 거절 뒤에는 이전 적용·취소와 초점을 전달하지 않는다.
    #[test]
    fn editing_again_expires_commands_without_changing_the_source()
    {
        let source = Uuid::from_u128(1);
        let previous = DraftActions::new(source);
        let mut active = previous;
        assert!(previous.current(Some(source), active));
        active.renew();
        assert_ne!(previous.id("grid"), active.id("grid"));
        assert!(!previous.current(Some(source), active));
        assert!(active.current(Some(source), active));
        assert!(!active.current(None, active));
        assert!(!active.current(Some(Uuid::from_u128(2)), active));
        assert!(!active.current(Some(source), DraftActions::new(source)));
        let resumed = active;
        active.renew();
        assert!(!resumed.current(Some(source), active));
        assert!(!previous.current(Some(source), active));
        assert_eq!(active.source, source);
    }
}

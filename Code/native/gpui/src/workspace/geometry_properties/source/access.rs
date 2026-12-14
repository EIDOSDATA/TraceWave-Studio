//! @brief 출처를 다시 열거나 탭과 부모 구간을 바꿀 때 이전 접근성 호출과 포인터 명령을 폐기한다.

use super::{Context, Div, Uuid, Window, Workspace};
use crate::workspace::Pane;
use gpui::{AccessibleAction, Stateful, prelude::*};
use std::rc::Rc;

/// @brief 같은 도체와 구간으로 돌아왔더라도 이미 닫은 화면의 요청은 받지 않는다.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Frame(Uuid);

impl Frame
{
    /// @brief 저장 개정과 무관한 화면 수명 식별자다.
    pub(super) fn new() -> Self
    {
        Self(Uuid::new_v4())
    }

    /// @brief AccessKit 노드는 새로 발급하고 외부에서 찾는 자동화 이름은 유지한다.
    pub(super) fn id(self) -> String
    {
        format!("geometry-source-{}", self.0)
    }

    /// @brief 대화상자 또는 초안 이탈 확인이 열린 동안에는 뒤쪽 명령을 실행하지 않는다.
    pub(super) fn accepts(self, workspace: &Workspace) -> bool
    {
        workspace.pane == Pane::Design && workspace.target_departure.is_none()
            && workspace.geometry_properties.as_ref().and_then(|editor| editor.source.as_ref()).is_some_and(|view|
            {
                view.frame == self && view.picking.is_none() && workspace.project.head() == view.revision
            })
    }

    /// @brief 클릭과 키보드, 화면 밖의 접근성 실행이 같은 식별자 확인을 거치도록 한다.
    pub(super) fn bind(self, button: Stateful<Div>, cx: &mut Context<Workspace>,
        run: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static) -> Stateful<Div>
    {
        self.bind_action(button, None, cx, run)
    }

    /// @brief 펼침 상태가 있는 단추는 Windows가 요청하는 펼치기 또는 접기도 같은 경로로 검사한다.
    pub(super) fn bind_action(self, button: Stateful<Div>, action: Option<AccessibleAction>,
        cx: &mut Context<Workspace>,
        run: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static) -> Stateful<Div>
    {
        let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx|
        {
            if self.accepts(workspace)
            {
                run(workspace, window, cx);
            }
        }));
        let mut button = button;
        if let Some(action) = action
        {
            let accessible = activate.clone();
            button = button.on_a11y_action(action, move |_, window, cx| accessible(&(), window, cx));
        }
        let click = activate.clone();
        button.on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 다시 그릴 때는 동일하게 유지하고 새 탭과 재진입에는 이전 노드를 돌려주지 않는다.
    #[test]
    fn reentering_a_page_invalidates_its_previous_elements()
    {
        let first = Frame::new();
        assert_eq!(first.id(), first.id());
        assert_ne!(first.id(), Frame::new().id());
    }
}

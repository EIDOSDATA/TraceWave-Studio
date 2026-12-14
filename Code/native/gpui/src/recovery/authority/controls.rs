//! @brief 조회 방법이나 요청 키의 표시 상태가 달라지면 이전 화면에 속한 조작을 만료한다.

use super::{Context, Div, Studio, Uuid, Window};
use gpui::{AccessibleAction, Stateful, prelude::*};
use std::rc::Rc;

/// @brief 입력 원문과 조회 토큰을 화면 식별자에 포함하지 않는다.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Controls(Uuid);

impl Controls
{
    /// @brief 조회창 진입, 방식 전환, 가리기와 다시 보기마다 새 접근성 경로를 만든다.
    pub(super) fn new() -> Self
    {
        Self(Uuid::new_v4())
    }

    /// @brief 입력과 단추의 공개 이름을 유지하고 부모 경로만 바꾼다.
    pub(super) fn id(self) -> String
    {
        format!("edit-authority-{}", self.0)
    }

    /// @brief 닫았거나 같은 프로젝트에 다시 연 창으로 이전 조작을 보내지 않는다.
    pub(super) fn active(self, studio: &Studio, window: &mut Window) -> bool
    {
        studio.authority.as_ref().is_some_and(|view| view.controls == self && view.read.is_rendered(window))
    }

    /// @brief 포인터와 Windows 접근성 실행 모두 현재 노출된 조회창에서만 처리한다.
    pub(super) fn bind(self, button: Stateful<Div>, cx: &mut Context<Studio>,
        run: fn(&mut Studio, &mut Window, &mut Context<Studio>)) -> Stateful<Div>
    {
        let activate = Rc::new(cx.listener(move |studio, _: &(), window, cx|
        {
            if self.active(studio, window)
            {
                run(studio, window, cx);
            }
        }));
        let click = activate.clone();
        button.on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
    }
}

/// @brief 같은 키를 다시 표시하거나 조회창을 다시 열 때만 접근성 경로가 달라져야 한다.
#[test]
fn showing_the_same_key_again_does_not_revive_old_actions()
{
    let shown = Controls::new();
    let hidden = Controls::new();
    let restored = Controls::new();
    let reopened = Controls::new();
    assert_eq!(shown.id(), shown.id());
    assert_ne!(shown.id(), hidden.id());
    assert_ne!(shown.id(), restored.id());
    assert_ne!(restored.id(), reopened.id());
}

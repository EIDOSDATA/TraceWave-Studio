//! @brief 조회 방법이나 요청 키의 표시 상태가 달라지면 이전 화면에 속한 조작을 만료한다.

use super::{Context, Div, Studio, Uuid, Window};
use gpui::{AccessibleAction, Stateful, prelude::*};
use std::rc::Rc;

/// @brief 입력 원문과 조회 토큰을 화면 식별자에 포함하지 않는다.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Controls
{
    frame: Uuid,
    read: Uuid,
}

impl Controls
{
    /// @brief 조회창 진입, 방식 전환, 가리기와 다시 보기마다 새 접근성 경로를 만든다.
    pub(super) fn new() -> Self
    {
        Self { frame: Uuid::new_v4(), read: Uuid::new_v4() }
    }

    /// @brief 입력과 단추의 공개 이름을 유지하고 부모 경로만 바꾼다.
    pub(super) fn id(self) -> String
    {
        format!("edit-authority-{}", self.frame)
    }

    /// @brief 입력기와 현재 초점은 유지하면서 이전 조회 단추만 만료한다.
    pub(super) fn renew_read(&mut self)
    {
        self.read = Uuid::new_v4();
    }

    /// @brief 같은 입력으로 돌아와도 이전 결과에서 얻은 단추를 복원하지 않는다.
    pub(super) fn read_id(self) -> String
    {
        format!("edit-authority-read-{}", self.read)
    }

    /// @brief 단순 커서 이동을 제외하고 공백 변경과 한글 조합의 시작 및 끝을 구분한다.
    pub(super) fn observe_input(&mut self, previous: &mut Option<String>, value: Option<&str>) -> bool
    {
        if previous.as_deref() == value
        {
            return false;
        }
        *previous = value.map(str::to_owned);
        self.renew_read();
        true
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

/// @brief 같은 키를 다시 입력해도 앞선 단추는 무효이며 입력기의 경로는 유지한다.
#[test]
fn request_edit_retires_the_lookup_even_when_the_key_is_restored()
{
    let original = Controls::new();
    let mut current = original;
    let mut previous = Some("원문".to_owned());
    assert!(!current.observe_input(&mut previous, Some("원문")));
    assert!(current == original);
    assert!(current.observe_input(&mut previous, Some("원문 ")));
    let padded = current;
    assert!(current.observe_input(&mut previous, None));
    assert!(current.observe_input(&mut previous, Some("원문")));
    assert_eq!(current.id(), original.id());
    assert_ne!(current.read_id(), original.read_id());
    assert_ne!(current.read_id(), padded.read_id());
    assert!(current != original);
}

/// @brief 같은 ID를 다시 읽어도 조회 전과 처리 중, 완료 후의 단추는 서로 다르다.
#[test]
fn finishing_the_same_lookup_retires_both_earlier_buttons()
{
    let before = Controls::new();
    let mut current = before;
    current.renew_read();
    let pending = current;
    current.renew_read();
    assert_eq!(current.id(), before.id());
    assert_ne!(pending.read_id(), before.read_id());
    assert_ne!(current.read_id(), pending.read_id());
    assert_ne!(current.read_id(), before.read_id());
}

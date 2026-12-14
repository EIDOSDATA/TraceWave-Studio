//! @brief 같은 자리에 새 확인이 열려도 이전 단추의 초점과 적용 명령을 이어받지 않는다.

use super::decision::Decision;
use super::{Context, PendingTargetInput, Window, Workspace};
use crate::workspace::{control_frame_base, label, named_control};
use gpui::{AccessibleAction, Div, Stateful, div, prelude::*, px, rgb};
use std::rc::Rc;

/// @brief 실제 적용할 작업과 남은 저장 단계를 구별해 삭제를 두 번 제안하지 않는다.
fn apply_title(removing: bool, editor_applied: bool, applied: bool, save: bool) -> &'static str
{
    match (removing, editor_applied, applied, save)
    {
        (_, _, true, _) | (_, true, _, true) => "저장 후 닫기",
        (_, true, _, false) => "적용한 개정 다시 확인",
        (true, _, _, true) => "목표 삭제·저장 후 닫기",
        (true, _, _, false) => "목표 삭제 적용",
        (false, _, _, true) => "적용·저장 후 닫기",
        (false, _, _, false) => "적용 후 닫기",
    }
}

impl PendingTargetInput
{
    /// @brief 제목의 닫기는 Esc처럼 입력을 남겨 두고 요청한 이동만 취소한다.
    pub(super) fn close_button(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let button = control_frame_base(format!("target-review-close-{}", self.token), "확인창 닫기", 73)
            .accessibility_id("target-review-close").flex_none().text_lg().child("×")
            .hover(|style| style.bg(rgb(0xdceaf8))).focus(|style| style.bg(rgb(0xc9def6)));
        let detail = if self.can_discard()
        {
            "입력을 유지하고 편집으로 돌아갑니다."
        }
        else
        {
            "적용된 개정을 유지하고 프로젝트로 돌아갑니다."
        };
        let close = crate::tool_icons::hint(button, "확인창 닫기", detail, Some("Esc".to_owned()));
        self.bind(close, Decision::Stay, cx)
    }

    /// @brief 계속 편집을 첫 초점으로 두고, 긴 비교표와 별도로 결정을 항상 보이게 한다.
    pub(super) fn actions(&self, cx: &mut Context<Workspace>) -> Div
    {
        let stay = if self.can_discard()
        {
            "계속 편집"
        }
        else
        {
            "프로젝트로 돌아가기"
        };
        let removing = self.removal.is_some() && self.can_discard();
        let save = self.action.saves_before_leaving() || self.editor_saves();
        let apply = apply_title(removing, self.editor_applied, self.applied_revision.is_some(), save);
        let (base, hover, focus) = if removing
        {
            (0xac3025, 0x98261f, 0x771d18)
        }
        else
        {
            (0x1464ce, 0x1157b3, 0x10488f)
        };
        let stay_button = named_control(format!("target-review-stay-{}", self.token), stay, 70)
            .accessibility_id("target-review-stay").track_focus(&self.focus)
            .focus(|style| style.bg(rgb(0xe7f1ff)).border_color(rgb(0x125ca5)));
        let apply_button = control_frame_base(format!("target-review-apply-{}", self.token), apply, 72)
            .accessibility_id("target-review-apply").child(apply)
            .bg(rgb(base)).text_color(rgb(0xffffff))
            .hover(move |style| style.bg(rgb(hover))).focus(move |style| style.bg(rgb(focus)));
        div().flex_none().flex().flex_wrap().items_center().gap_2()
            .border_t_1().border_color(rgb(0xd5deea)).pt_3()
            .child(label("target-review-escape", format!("Esc · {stay}")).flex_1().min_w(px(110.)))
            .child(self.bind(stay_button, Decision::Stay, cx))
            .when(self.can_discard(), |panel|
            {
                let discard = named_control(format!("target-review-discard-{}", self.token), "입력 버리기", 71)
                    .accessibility_id("target-review-discard");
                panel.child(self.bind(discard, Decision::Discard, cx))
            })
            .child(self.bind(apply_button, Decision::Apply, cx))
    }

    /// @brief 접근성 실행과 일반 클릭에 같은 확인 식별자를 전달한다.
    fn bind(&self, button: Stateful<Div>, decision: Decision, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let token = self.token;
        let activate = Rc::new(cx.listener(move |view, _: &(), window: &mut Window, cx|
        {
            view.decide_input(token, decision, window, cx);
        }));
        let click = activate.clone();
        button.on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
    }
}

#[cfg(test)]
mod tests
{
    use super::apply_title;

    /// @brief 삭제 전에는 대상과 저장 여부를 밝히고 적용 후 재시도에는 저장만 제시한다.
    #[test]
    fn removal_is_explicit_until_applied()
    {
        assert_eq!(apply_title(true, false, false, false), "목표 삭제 적용");
        assert_eq!(apply_title(true, false, false, true), "목표 삭제·저장 후 닫기");
        assert_eq!(apply_title(true, false, true, true), "저장 후 닫기");
        assert_eq!(apply_title(false, true, false, true), "저장 후 닫기");
        assert_eq!(apply_title(false, false, false, false), "적용 후 닫기");
    }
}

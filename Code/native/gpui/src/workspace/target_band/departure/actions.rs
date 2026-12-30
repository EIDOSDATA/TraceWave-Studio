//! @brief 같은 자리에 새 확인이 열려도 이전 단추의 초점과 적용 명령을 이어받지 않는다.

use super::decision::Decision;
use super::{Context, PendingTargetInput, TargetDeparture, Window, Workspace};
use crate::workspace::{control_frame_base, label, named_control};
use gpui::{AccessibleAction, Div, Stateful, div, prelude::*, px, rgb};
use std::rc::Rc;

/// @brief 실제 적용할 작업과 남은 저장 단계를 구별해 삭제를 두 번 제안하지 않는다.
fn apply_title(action: TargetDeparture, removing: bool, editor_applied: bool, applied: bool, editor_saves: bool)
    -> &'static str
{
    if matches!(action, TargetDeparture::OriginalProject)
    {
        return match (removing, editor_applied || applied)
        {
            (_, true) => "저장 후 복귀",
            (true, false) => "목표 삭제·저장 후 복귀",
            (false, false) => "적용·저장 후 복귀",
        };
    }
    let save = action.saves_before_leaving() || editor_saves;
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

/// @brief Esc와 확인창 닫기 모두 원래 프로젝트로 이동하지 않고 현재 작업을 유지한다.
fn stay_text(action: TargetDeparture, can_discard: bool) -> (&'static str, &'static str)
{
    match (action, can_discard)
    {
        (TargetDeparture::OriginalProject, true) => ("계속 편집", "입력을 유지하고 사본에서 계속 편집합니다."),
        (TargetDeparture::OriginalProject, false) => ("사본에 머무르기", "적용한 개정을 유지하고 사본에 머무릅니다."),
        (_, true) => ("계속 편집", "입력을 유지하고 편집으로 돌아갑니다."),
        (_, false) => ("프로젝트로 돌아가기", "적용된 개정을 유지하고 프로젝트로 돌아갑니다."),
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
        let (_, detail) = stay_text(self.action, self.can_discard());
        let close = crate::tool_icons::hint(button, "확인창 닫기", detail, Some("Esc".to_owned()));
        self.bind(close, Decision::Stay, cx)
    }

    /// @brief 계속 편집을 첫 초점으로 두고, 긴 비교표와 별도로 결정을 항상 보이게 한다.
    pub(super) fn actions(&self, refresh_only: bool, cx: &mut Context<Workspace>) -> Div
    {
        let (stay, _) = stay_text(self.action, self.can_discard());
        let removing = self.removal.is_some() && self.can_discard();
        let apply = if refresh_only
        {
            match self.action
            {
                TargetDeparture::OriginalProject => "갱신 후 복귀",
                _ => "갱신 후 닫기",
            }
        }
        else
        {
            apply_title(self.action, removing, self.editor_applied, self.applied_revision.is_some(), self.editor_saves())
        };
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
            .child(label("target-review-escape", format!("Esc · {stay}")).text_xs().flex_1().min_w(px(110.)))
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
    use super::{TargetDeparture, apply_title, stay_text};

    /// @brief 삭제 전에는 대상과 저장 여부를 밝히고 적용 후 재시도에는 저장만 제시한다.
    #[test]
    fn removal_is_explicit_until_applied()
    {
        let dismiss = TargetDeparture::Dismiss;
        let close = TargetDeparture::CloseWindow;
        assert_eq!(apply_title(dismiss, true, false, false, false), "목표 삭제 적용");
        assert_eq!(apply_title(close, true, false, false, false), "목표 삭제·저장 후 닫기");
        assert_eq!(apply_title(close, true, false, true, false), "저장 후 닫기");
        assert_eq!(apply_title(close, false, true, false, false), "저장 후 닫기");
        assert_eq!(apply_title(dismiss, false, false, false, false), "적용 후 닫기");
        assert_eq!(apply_title(dismiss, false, false, false, true), "적용·저장 후 닫기");
    }

    /// @brief 원본 복귀에서 이미 적용된 이름 변경이나 목표 삭제를 다시 제안하지 않는다.
    #[test]
    fn returning_to_original_only_saves_after_applying()
    {
        let action = TargetDeparture::OriginalProject;
        assert_eq!(apply_title(action, false, false, false, false), "적용·저장 후 복귀");
        assert_eq!(apply_title(action, true, false, false, false), "목표 삭제·저장 후 복귀");
        assert_eq!(apply_title(action, true, false, true, false), "저장 후 복귀");
        assert_eq!(apply_title(action, false, true, false, true), "저장 후 복귀");
    }

    /// @brief 적용 후 원본 복귀 취소와 본창 닫기 취소의 목적지를 구분한다.
    #[test]
    fn cancelling_return_keeps_the_copy_open()
    {
        let action = TargetDeparture::OriginalProject;
        assert_eq!(stay_text(action, true).0, "계속 편집");
        let (stay, detail) = stay_text(action, false);
        assert_eq!(stay, "사본에 머무르기");
        assert!(detail.contains("사본에 머무릅니다"));
        assert_eq!(stay_text(TargetDeparture::CloseWindow, false).0, "프로젝트로 돌아가기");
    }
}

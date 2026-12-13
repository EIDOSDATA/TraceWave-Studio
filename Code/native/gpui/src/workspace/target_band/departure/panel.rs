//! @brief 확인한 항목과 기존 값, 새 입력을 한 표로 읽고 이동·저장 범위를 선택한다.

use super::decision::Decision;
use super::{Context, PendingTargetInput, Uuid, Window, Workspace};
use crate::workspace::{control, control_frame_base, label, section_title};
use gpui::{AccessibleAction, Div, KeyDownEvent, Role, Stateful, div, prelude::*, px, rems, rgb};
use std::rc::Rc;

impl PendingTargetInput
{
    /// @brief 저장 단계에 도달한 편집을 버릴 수 있는 새 초안으로 표시하지 않는다.
    pub(in crate::workspace) fn render(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let token = self.token;
        let apply = if self.applied || (self.editor_applied && self.editor_saves())
        {
            "저장 후 닫기"
        }
        else if self.action.saves_before_leaving() || self.editor_saves()
        {
            "적용·저장 후 닫기"
        }
        else if self.editor_applied
        {
            "적용한 개정 다시 확인"
        }
        else
        {
            "적용 후 닫기"
        };
        let title = if self.can_discard()
        {
            "적용하지 않은 입력이 있습니다"
        }
        else
        {
            "적용한 개정을 확인하십시오"
        };
        let description = if self.can_discard()
        {
            "프로젝트 원본에는 아직 반영되지 않았습니다. 입력을 버리면 아래 초안만 사라집니다."
        }
        else
        {
            "이미 적용한 명령은 반복하지 않습니다. 남은 저장 또는 화면 갱신만 다시 확인합니다."
        };
        let stay = if !self.can_discard()
        {
            "프로젝트로 돌아가기"
        }
        else
        {
            "계속 편집"
        };
        let actions = div().flex_none().flex().flex_wrap().items_center().gap_2()
            .child(label("target-review-escape", format!("Esc · {stay}")).flex_1().min_w(px(110.)))
            .child(button(control("target-review-stay", stay, 70).track_focus(&self.focus), token, Decision::Stay, cx))
            .when(self.can_discard(), |panel| panel.child(button(
                control("target-review-discard", "입력 버리기", 71), token, Decision::Discard, cx)))
            .child(button(control_frame_base("target-review-apply", apply, 72).child(apply)
                .bg(rgb(0x1464ce)).text_color(rgb(0xffffff))
                .hover(|style| style.bg(rgb(0x1157b3))).focus(|style| style.bg(rgb(0x10488f))),
                token, Decision::Apply, cx));
        div().id("target-review-card").accessibility_id("target-review-card").role(Role::Group)
            .aria_label(title).w_full().min_w_0().max_w(rems(54.)).max_h(gpui::relative(1.)).min_h_0()
            .flex().flex_col().gap_3()
            .p_4().border_1().border_color(rgb(0xd5deea)).bg(rgb(0xffffff)).text_color(rgb(0x20344c)).text_sm()
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx|
            {
                if event.keystroke.key == "escape"
                {
                    cx.stop_propagation();
                    view.decide_input(token, Decision::Stay, window, cx);
                }
            }))
            .child(section_title(title).flex_none().bg(rgb(0xf4f7fb)).p_2())
            .child(div().id("target-review-body").w_full().min_h_0().flex().flex_col().gap_3().overflow_y_scroll()
                .child(label("target-review-action", self.action.description().to_owned()))
                .child(label("target-review-editor", self.title.clone()))
                .when(!self.comparisons.is_empty(), |view| view.child(self.table()))
                .child(label("target-review-preservation", description.to_owned())
                    .bg(rgb(0xe7f1ff)).text_color(rgb(0x1157b3)).p_2())
                .when_some(self.error.as_ref(), |view, error| view.child(div().id("target-review-error")
                    .accessibility_id("target-review-error").role(Role::Alert).aria_label(error.clone())
                    .bg(rgb(0xffefed)).text_color(rgb(0x91251e)).p_2().child(error.clone()))))
            .child(actions)
    }

    /// @brief 모든 열과 행에 읽기 순서를 붙이고 기존 자동화 식별자를 유지한다.
    fn table(&self) -> Stateful<Div>
    {
        let after = if self.can_discard()
        {
            "미적용 입력"
        }
        else
        {
            "적용한 입력"
        };
        let headers = [("target-review-field", "항목"), ("target-review-before", "기존 값"), ("target-review-after", after)];
        let header = div().id("target-review-header").role(Role::Row).aria_row_index(0)
            .w_full().grid().grid_cols(3).gap_2().p_2().bg(rgb(0xe8eff7))
            .children(headers.into_iter().enumerate().map(|(index, (id, title))|
            {
                div().id(id).accessibility_id(id).role(Role::ColumnHeader).aria_column_index(index)
                    .aria_label(title).child(title)
            }));
        div().id("target-review-comparison").accessibility_id("target-review-comparison").role(Role::Table)
            .aria_label(format!("{} · 기존 값과 {after}", self.title))
            .aria_row_count(self.comparisons.len() + 1).aria_column_count(3)
            .flex().flex_col().gap_1().child(header)
            .children(self.comparisons.iter().enumerate().map(|(index, (name, previous, current))|
            {
                let id = format!("target-review-row-{index}");
                let before = visible(previous);
                let draft = visible(current);
                let cells = [("label", name.as_str()), ("before", before), ("after", draft)];
                div().id(id.clone()).accessibility_id(id).role(Role::Row).aria_row_index(index + 1)
                    .aria_label(format!("{name} · 기존 값 {before} · {after} {draft}"))
                    .p_2().w_full().min_w_0().grid().grid_cols(3).gap_2().border_b_1().border_color(rgb(0xd5deea))
                    .children(cells.into_iter().enumerate().map(|(column, (key, text))|
                    {
                        label(format!("{name}-{key}"), text.to_owned()).role(Role::Cell).aria_column_index(column)
                            .aria_label(text.to_owned()).min_w_0()
                    }))
            }))
    }
}

/// @brief 빈 입력을 사용자가 실제로 입력한 공백이나 미정 선택과 구분한다.
fn visible(value: &str) -> &str
{
    if value.is_empty()
    {
        "빈 입력"
    }
    else
    {
        value
    }
}

/// @brief 접근성 실행과 일반 클릭 모두 현재 확인 카드만 처리한다.
fn button(
    button: Stateful<Div>, token: Uuid, decision: Decision, cx: &mut Context<Workspace>,
) -> Stateful<Div>
{
    let activate = Rc::new(cx.listener(move |view, _: &(), window: &mut Window, cx|
    {
        view.decide_input(token, decision, window, cx);
    }));
    let click = activate.clone();
    button.on_click(move |_, window, cx| click(&(), window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
}

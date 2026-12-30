//! @brief 문헌의 입력과 계산 근거를 좌우로 나누고 두 영역을 독립적으로 스크롤한다.

use super::super::{LiteratureView, Workspace, control, input_action, label, section_title, string};
use gpui::{Context, Div, Role, div, prelude::*, rgb};

impl LiteratureView
{
    /// @brief 입력을 확인해도 도체를 생성하지 않고, 후보 검토 후에만 적용 동작으로 이동한다.
    pub(in crate::workspace::literature) fn render_inputs(&self, cx: &mut Context<Workspace>) -> Div
    {
        let frame = self.review_frame.id();
        let left = div().id(format!("literature-scroll-{frame}")).accessibility_id("literature-scroll")
            .role(Role::Group).aria_label("후보 생성 방식과 치수").min_w_0().min_h_0().flex_1()
            .overflow_y_scroll().track_scroll(&self.scroll).child(self.form(cx));
        let right = div().id(format!("literature-input-evidence-{frame}")).accessibility_id("literature-input-evidence")
            .role(Role::Group).aria_label("원문 조건과 계산 근거").min_w_0().min_h_0().flex_1()
            .border_l_1().border_color(rgb(0xd5deea)).overflow_y_scroll()
            .track_scroll(&self.notes_scroll).child(self.notes(cx));
        let footer = div().id(format!("literature-actions-{frame}")).flex().flex_wrap().gap_2()
            .child(control("literature-back", "카드 선택", 158)
                .on_click(input_action(self.review_frame, cx, Workspace::show_cards)))
            .child(control("literature-input-check", "입력과 계산 확인", 159)
                .on_click(input_action(self.review_frame, cx, Workspace::check_literature_inputs)))
            .child(control("literature-review", "후보 검토", 160).track_focus(&self.review_focus)
                .bg(rgb(0xe7f1ff)).border_color(rgb(0x1464ce))
                .on_click(input_action(self.review_frame, cx, |workspace, _, cx| workspace.review_literature(cx))))
            .child(control("literature-close", "설계로 돌아가기", 162)
                .on_click(input_action(self.review_frame, cx, Workspace::close_literature)));
        div().flex().flex_col().flex_1().min_h_0().min_w_0().text_sm().p_3().gap_2()
            .child(section_title(format!("입력값과 초기식 · {}", super::super::captions::title(self.card()))))
            .child(label("literature-input-revision", format!("기준 개정 {} · 입력 변경 시 이전 검토 해제",
                string(&self.context["expected_revision"]))))
            .child(div().flex().flex_1().min_h_0().min_w_0().gap_2().child(left).child(right))
            .when_some(self.error.as_ref(), |panel, error| panel.child(div().id("literature-error")
                .accessibility_id("literature-error").role(Role::Alert).aria_label(error.clone()).child(error.clone())))
            .child(footer)
    }
}

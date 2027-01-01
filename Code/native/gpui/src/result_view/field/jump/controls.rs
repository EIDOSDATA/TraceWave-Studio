//! @brief 표본 번호를 한 번에 입력하거나 표시한 범위 안에서 수정할 수 있는 입력과 이동 단추다.

use super::{FieldView, Note, Workspace, submit};
use crate::result_view::status;
use crate::workspace::control;
use gpui::{AccessibleAction, Context, Div, KeyDownEvent, Role, div, prelude::*, px, rgb};
use std::rc::Rc;

impl FieldView
{
    /// @brief 화면에서 세는 번호를 표시하고 확정하지 않은 입력은 현재 좌표와 구분한다.
    pub(in crate::result_view::field) fn marker_entry(&self, cx: &mut Context<Workspace>) -> Div
    {
        let jump = &self.jump;
        let field = jump.input.get_or_init(||
        {
            cx.new(|cx|
            {
                let mut note = Note::new("field-jump-number", "표시 번호", cx)
                    .with_value((self.marker + 1).to_string()).select_initial_value();
                note.focus = jump.entry.handle();
                note.dock_in_header(cx);
                note
            })
        });
        let keys = field.clone();
        let entry = div().min_w(px(136.)).flex_1().child(field.clone())
            .on_key_down(cx.listener(move |workspace, event: &KeyDownEvent, window, cx|
            {
                let key = event.keystroke.key.as_str();
                if !event.keystroke.modifiers.modified() && matches!(key, "enter" | "escape")
                    && keys.read(cx).committed_value().is_some()
                {
                    cx.stop_propagation();
                    submit(workspace, &keys, key == "escape", window, cx);
                }
            }));
        let input = field.clone();
        let handler = Rc::new(cx.listener(move |workspace, _: &(), window, cx|
        {
            submit(workspace, &input, false, window, cx);
        }));
        let click = handler.clone();
        let button = crate::tool_icons::hint(control("field-jump-apply", "이동", 75), "표본 번호 이동",
            "표시한 영역에서 첫 표본을 1로 셉니다. 단면에 숫자를 입력하면 바로 편집합니다. Esc로 취소합니다.",
            Some("Enter".to_owned()))
            .on_click(move |_, window, cx| click(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| handler(&(), window, cx));
        // 표본 이동으로 입력이 다시 만들어지면 이전 입력의 실행과 초점도 함께 만료한다.
        let row = div().id(("field-jump-controls", field.entity_id())).w_full().max_w(px(248.)).flex().items_center().gap_2()
            .child(entry).child(jump.apply.track(button));
        // @brief 잘못된 번호를 고칠 때도 같은 한 줄을 사용해 투영 안내를 밀어내지 않는다.
        let message = if let Some(issue) = &jump.issue
        {
            div().id("field-jump-error").accessibility_id("field-jump-error").role(Role::Alert)
                .aria_label(issue.clone()).text_xs().px_1().bg(rgb(0xffefed)).text_color(rgb(0x91251e))
                .child(issue.clone())
        }
        else
        {
            status("field-keyboard", "숫자와 Enter · 방향키 · Home 처음 · End 끝".to_owned()).text_xs()
        };
        jump.entry.track_input(div().flex().flex_wrap().items_center().gap_x_3().gap_y_1()
            .child(row).child(message))
    }
}

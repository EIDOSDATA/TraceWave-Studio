//! @brief 표본 번호 입력, 키보드 확정과 취소, Windows 접근성 실행을 한 곳에 연결한다.

use super::{ImportView, Jump, Note, Workspace, submit};
use crate::workspace::control;
use gpui::{Context, Div, KeyDownEvent, Role, Stateful, div, prelude::*, px, rgb};

impl Jump
{
    /// @brief 표본 수와 무관하게 이전·다음 단추와 같은 줄을 우선하고 좁으면 묶음 단위로 줄을 바꾼다.
    pub(in crate::result_view::import) fn controls(&self, import: &ImportView, pager: Div, cx: &mut Context<Workspace>) -> Div
    {
        let visit = self.selection.visit;
        let field = self.input.get_or_init(||
        {
            cx.new(|cx|
            {
                let mut note = Note::new("import-sample-number", "표본 번호", cx)
                    .with_value((self.selection.position.row + 1).to_string()).select_initial_value();
                note.focus = import.jump_focus[0].handle();
                note.dock_in_header(cx);
                note
            })
        });
        let keys = field.clone();
        let entry = div().w(px(142.)).child(field.clone())
            .on_key_down(cx.listener(move |workspace, event: &KeyDownEvent, window, cx|
            {
                let key = event.keystroke.key.as_str();
                if !event.keystroke.modifiers.modified() && matches!(key, "enter" | "escape")
                    && keys.read(cx).committed_value().is_some() && visit.active(workspace, window, cx)
                {
                    cx.stop_propagation();
                    submit(workspace, &keys, key == "escape", window, cx);
                }
            }));
        let input = field.clone();
        let button = crate::tool_icons::hint(control("import-sample-go", "이동", 50).aria_label("표본 번호로 이동"),
            "표본 번호로 이동", "표에서 숫자를 입력하면 번호를 바꿉니다. Esc로 취소합니다.", Some("Enter".to_owned()));
        let apply = visit.invoke(button, cx, move |workspace, window, cx|
        {
            submit(workspace, &input, false, window, cx);
        });
        let number = div().flex().items_center().gap_1().child(entry).child(import.jump_focus[1].track(apply));
        // 번호 입력과 이동·쪽 단추를 같은 표본 선택에 묶는다.
        import.jump_focus[0].track_input(div().id(("import-sample-controls", field.entity_id())).flex().flex_col().gap_1()
            .child(div().flex().flex_wrap().items_center().gap_2().child(number).child(pager))
            .children(self.alert()))
    }

    /// @brief 범위를 벗어나면 표와 원문은 그대로 두고 입력 칸 바로 아래에서 수정할 범위를 알린다.
    fn alert(&self) -> Option<Stateful<Div>>
    {
        let message = self.issue.clone()?;
        Some(div().id("import-sample-error").accessibility_id("import-sample-error").role(Role::Alert)
            .aria_label(message.clone()).text_xs().px_1().bg(rgb(0xffefed)).text_color(rgb(0x91251e)).child(message))
    }
}

//! @brief 스크롤하는 본문 밖에 두 축의 입력과 조회 단추를 고정한다.

use super::{App, Editor, Entity, FieldView, FocusHandle, IDS, Note};
use crate::result_view::{Tab, status};
use crate::workspace::{Workspace, control};
use gpui::{AccessibleAction, Context, Div, FontWeight, KeyDownEvent, Role, Window, div, prelude::*, px, rgb};
use std::rc::Rc;

impl Editor
{
    /// @brief 표본 수는 그대로 표시하고 두 시작 번호에만 1을 더한다.
    pub(super) fn values(&self) -> [usize; 4]
    {
        let region = self.applied;
        [region.u_start + 1, region.u_count, region.v_start + 1, region.v_count]
    }

    /// @brief 전체 단면을 읽거나 초안을 취소할 때만 네 입력을 현재 범위에 맞춘다.
    pub(super) fn restore(&mut self, cx: &mut App)
    {
        self.issue = None;
        if let Some(fields) = self.inputs.get()
        {
            for (input, value) in fields.iter().zip(self.values())
            {
                input.update(cx, |note, cx| note.replace_value(&value.to_string(), cx));
            }
        }
    }

    /// @brief 단면이 정해진 뒤 한 번만 입력을 만들고 같은 화면의 다시 그리기에는 초안을 남긴다.
    fn fields(&self, cx: &mut Context<Workspace>) -> &[Entity<Note>; 4]
    {
        self.inputs.get_or_init(||
        {
            let values = self.values();
            std::array::from_fn(|index|
            {
                let axis = &self.axes[index / 2];
                let label = if index % 2 == 0 { "시작" } else { "개수" };
                cx.new(|cx|
                {
                    let mut note = Note::new(IDS[index], format!("{axis} {label}"), cx)
                        .with_value(values[index].to_string()).with_tab_index(54 + index as isize);
                    note.dock_in_header(cx);
                    note
                })
            })
        })
    }
}

#[derive(Clone, Copy)]
enum Action
{
    Read,
    Full,
    Restore,
}

/// @brief 포인터, 접근성 실행과 입력란의 Enter가 같은 원문 검증과 초점 복귀를 거친다.
fn activate(workspace: &mut Workspace, request: uuid::Uuid, action: Action,
    inputs: &[Entity<Note>; 4], window: &mut Window, cx: &mut Context<Workspace>)
{
    let focus = workspace.update_results(|view, project| -> Option<FocusHandle>
    {
        if view.tab != Tab::Field || view.field.slice_request != request
        {
            return None;
        }
        let field = &mut view.field;
        if matches!(action, Action::Restore)
        {
            let editor = field.editor.as_mut()?;
            if editor.inputs.get()? != inputs || inputs.iter().any(|input| input.read(cx).committed_value().is_none())
            {
                return None;
            }
            editor.restore(cx);
            return field.chart_handle();
        }
        field.query_region(inputs, matches!(action, Action::Full), project, &view.detail, cx)
    });
    if let Some(focus) = focus.flatten()
    {
        focus.focus(window, cx);
    }
    cx.notify();
}

impl FieldView
{
    /// @brief 전체 축의 크기와 고정 조회 명령을 함께 표시하고 미기록 결과에서는 숨긴다.
    pub(in crate::result_view) fn toolbar(&self, cx: &mut Context<Workspace>) -> Option<Div>
    {
        let editor = self.editor.as_ref()?;
        let fields = editor.fields(cx);
        let [u, v] = &editor.axes;
        let [width, height] = editor.dimensions;
        let total = format!("{u} {width}개 · {v} {height}개");
        let narrow = self.viewport.bounds().size.width < px(840.);
        // 좁은 창에서 전체 개수를 축별로 나누면 세 자리 초안도 커서와 함께 읽을 수 있다.
        let info = div().flex_none().flex().flex_col().text_xs()
            .when(narrow, |info| info.child(
                status("field-roi-total", format!("{u} {width}개\n{v} {height}개"))
                    .aria_value(total.clone()).text_xs().line_height(gpui::rems(1.))))
            .when(!narrow, |info| info
                .child(div().font_weight(FontWeight::SEMIBOLD).child("표본 범위"))
                .child(status("field-roi-total", total).text_xs()));
        let request = self.slice_request;
        let keys = fields.clone();
        let entries = div().flex().flex_wrap().gap_2().items_center()
            .when(narrow, |row| row.flex_1().min_w(px(353.)).gap(px(3.)))
            .on_key_down(cx.listener(move |workspace, event: &KeyDownEvent, window, cx|
            {
                if event.keystroke.modifiers.modified()
                    || keys.iter().any(|input| input.read(cx).committed_value().is_none())
                {
                    return;
                }
                let action = match event.keystroke.key.as_str()
                {
                    "enter" => Action::Read,
                    "escape" => Action::Restore,
                    _ => return,
                };
                cx.stop_propagation();
                activate(workspace, request, action, &keys, window, cx);
            }))
            .children(fields.iter().map(|input| div()
                .when(narrow, |cell| cell.min_w(px(86.)).flex_1())
                .when(!narrow, |cell| cell.w(px(124.)).flex_none())
                .child(input.clone())));
        let mut buttons = div().flex_none().flex().items_center().gap_1();
        for (id, title, order, action) in [
            ("field-roi-apply", "영역 조회", 58, Action::Read),
            ("field-roi-full", "전체 단면", 59, Action::Full),
        ]
        {
            let fields = fields.clone();
            let handler = Rc::new(cx.listener(move |workspace, _: &(), window, cx|
            {
                activate(workspace, request, action, &fields, window, cx);
            }));
            let click = handler.clone();
            let (guide, shortcut) = match action
            {
                Action::Read => ("첫 표본 번호는 1입니다. 각 축의 시작과 개수를 입력한 후 조회합니다. Esc로 입력을 되돌립니다.", Some("Enter".to_owned())),
                _ => ("이 단면의 모든 표본을 불러와 색 범위를 다시 계산합니다.", None),
            };
            let button = crate::tool_icons::hint(control(id, title, order), title, guide, shortcut);
            buttons = buttons.child(button
                .when(narrow, |button| button.text_sm().px(px(4.)))
                .when(matches!(action, Action::Read), |button| button
                    .text_color(rgb(0x114f9a)).border_color(rgb(0x5281b8)).bg(rgb(0xe5eefc)))
                .focus(|style| style.bg(rgb(0xd5e7ff)).border_color(rgb(0x20344c)))
                .on_click(move |_, window, cx| click(&(), window, cx))
                .on_a11y_action(AccessibleAction::Click, move |_, window, cx| handler(&(), window, cx)));
        }
        let row = div().id(format!("field-roi-{request}")).accessibility_id("field-roi").role(Role::Group)
            .aria_label("단면 표본 범위 · 첫 번호 1 · Enter 조회 · Esc 입력 취소")
            .flex().flex_wrap().gap_x_3().gap_y_1().items_center()
            .when(narrow, |row| row.gap_x(px(3.)))
            .child(info).child(entries).child(buttons);
        let bar = div().flex_none().w_full().flex().flex_col().text_sm().px_3().py_1()
            .border_b_1().border_color(rgb(0xd5deea)).bg(rgb(0xf4f7fb)).child(row);
        Some(bar.when_some(editor.issue.as_ref(), |bar, message|
        {
            bar.child(div().id("field-roi-error").accessibility_id("field-roi-error").role(Role::Alert)
                .aria_label(message.clone()).bg(rgb(0xffefed)).text_color(rgb(0x91251e)).px_2().py_1()
                .when(narrow, |warning| warning.py_0().text_xs().line_height(gpui::rems(1.)))
                .child(message.clone()))
        }))
    }
}

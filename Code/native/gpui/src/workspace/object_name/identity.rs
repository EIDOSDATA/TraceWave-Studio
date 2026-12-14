//! @brief 이름과 독립적인 읽기 전용 UUID를 표시하고 명시적인 복사 명령에만 전달한다.

use super::{NameEdit, Workspace, control, label};
use crate::workspace::FocusTarget;
use gpui::{AccessibleAction, ClipboardItem, Context, Div, Window, div, prelude::*};
use std::rc::Rc;
use uuid::Uuid;

/// @brief 운영체제 쓰기는 호출자에게 맡기고 실제 메뉴·속성 모두 정규 UUID 한 개만 만든다.
pub(super) fn copy(id: Uuid, sink: impl FnOnce(ClipboardItem))
{
    sink(ClipboardItem::new_string(id.to_string()));
}

pub(super) struct Controls
{
    details: FocusTarget,
    copy: FocusTarget,
}

impl Controls
{
    /// @brief 편집기 아래에 있는 두 명령도 작은 창에서 도크 뒤에 가려지지 않게 한다.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self { details: FocusTarget::new(53, window, cx), copy: FocusTarget::new(54, window, cx) }
    }
}

impl NameEdit
{
    /// @brief 원래 편집 명령과 객체 ID가 모두 일치하는 경우에만 내부 정보를 펼치거나 복사한다.
    pub(super) fn identity_controls(&self, cx: &mut Context<Workspace>) -> Div
    {
        let token = self.command;
        let id = self.id;
        let expanded = self.show_id;
        let (title, action) = if expanded
        {
            ("고유 ID 숨기기", AccessibleAction::Collapse)
        }
        else
        {
            ("고유 ID 보기", AccessibleAction::Expand)
        };
        let toggle = Rc::new(cx.listener(move |view, _: &(), _, cx|
        {
            if let Some(editor) = view.object_name.as_mut().filter(|edit| edit.command == token && edit.id == id && edit.show_id == expanded)
            {
                editor.show_id = !expanded;
                cx.notify();
            }
        }));
        let show = toggle.clone();
        let accessible = toggle.clone();
        let button = control("object-name-details", title, 53).aria_expanded(expanded)
            .on_click(move |_, window, cx| show(&(), window, cx))
            .on_a11y_action(action, move |_, window, cx| accessible(&(), window, cx))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| toggle(&(), window, cx));
        div().flex().flex_col().gap_1().min_w_0().child(self.identity.details.track(button))
            .when(expanded, |panel|
            {
                let transfer = Rc::new(cx.listener(move |view, _: &(), _, cx|
                {
                    if view.object_name.as_ref().is_some_and(|edit| edit.command == token && edit.id == id && edit.show_id)
                    {
                        copy(id, |item| cx.write_to_clipboard(item));
                    }
                }));
                let click = transfer.clone();
                let button = control("object-name-copy-id", "고유 ID 복사", 54)
                    .aria_description(id.to_string())
                    .on_click(move |_, window, cx| click(&(), window, cx))
                    .on_a11y_action(AccessibleAction::Click, move |_, window, cx| transfer(&(), window, cx));
                panel.child(label("object-name-id", format!("고유 ID {id}")))
                    .child(self.identity.copy.track(button))
            })
    }
}

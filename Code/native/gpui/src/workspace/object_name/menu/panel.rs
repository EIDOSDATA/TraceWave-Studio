//! @brief 메뉴 이동·명령 실행과 포인터 및 보조 기술에서 공유하는 메뉴 표시다.

use super::{NameMenu, ShortcutCommand, Workspace, current};
use crate::workspace::{control_frame_base, label};
use gpui::{AccessibleAction, AnyElement, Context, FocusHandle, KeyDownEvent, Window, Role,
    anchored, deferred, div, prelude::*, px, rgb};
use std::rc::Rc;
use uuid::Uuid;

#[derive(Clone, Copy)]
enum Command
{
    Rename,
    Copy,
    Close,
}

/// @brief 메뉴에서만 순환 이동한다. 미저장 개정의 읽기 전용 메뉴에는 이름 변경 단추가 없다.
pub(super) fn destination(key: &str, shift: bool, index: usize, count: usize) -> Option<usize>
{
    match key
    {
        "home" => Some(0),
        "end" => Some(count - 1),
        "tab" if shift => Some((index + count - 1) % count),
        "up" => Some((index + count - 1) % count),
        "down" | "tab" => Some((index + 1) % count),
        _ => None,
    }
}

impl NameMenu
{
    /// @brief 창의 경계에서 벗어나지 않게 하고 원래 도형의 선택과 메뉴 대상 이름을 구별한다.
    pub(in crate::workspace) fn render(&self, cx: &mut Context<Workspace>) -> AnyElement
    {
        let token = self.token;
        let id = self.target.key().1;
        let shortcut = ShortcutCommand::Rename.shortcut(current(cx).shortcuts);
        let item = |action: Command, key: &'static str, text: &'static str, hint: &str,
            handle: &FocusHandle, cx: &mut Context<Workspace>|
        {
            let invoke = Rc::new(cx.listener(move |view, _: &(), window, cx|
            {
                view.run_name_menu(token, action, window, cx);
            }));
            let click = invoke.clone();
            control_frame_base(key, text, 61).track_focus(handle).role(Role::MenuItem)
                .aria_description(hint.to_owned()).w_full().flex().items_center().justify_between()
                .border_1().border_color(rgb(0xffffff)).text_size(px(14.)).text_color(rgb(0x20344c))
                .hover(|style| style.bg(rgb(0xe9f1fb)))
                .focus(|style| style.border_color(rgb(0x1464ce)).bg(rgb(0xe2efff)))
                .child(text).child(div().text_size(px(12.)).child(hint.to_owned()))
                .on_click(move |_, window, cx| click(&(), window, cx))
                .on_a11y_action(AccessibleAction::Click, move |_, window, cx| invoke(&(), window, cx))
        };
        let panel = div().id("object-menu").accessibility_id("object-menu").role(Role::Menu)
            .aria_label(format!("{} · 바로 가기 메뉴", self.title)).track_focus(&self.scope)
            .occlude().w(px(336.)).flex().flex_col().p_1().gap_1().bg(rgb(0xffffff))
            .border_1().border_color(rgb(0x98aec6)).rounded(px(5.)).shadow_md()
            .child(label("object-menu-target", self.title.clone()).truncate().px_2().text_color(rgb(0x20344c)))
            .child(label("object-menu-id", id.to_string()).px_2().text_size(px(12.)).text_color(rgb(0x425970)))
            .child(div().h(px(1.)).bg(rgb(0xd5deea)))
            .when_some(self.rename.as_ref(), |panel, focus|
            {
                panel.child(item(Command::Rename, "object-menu-rename", "이름 바꾸기", &shortcut, focus, cx))
            })
            .when(self.rename.is_none(), |panel|
            {
                panel.child(label("object-menu-unsaved", "적용한 개정을 저장한 뒤 이름을 바꿀 수 있습니다.".into()).px_2())
            })
            .child(item(Command::Copy, "object-menu-copy-id", "고유 ID 복사", "UUID", &self.copy, cx))
            .child(item(Command::Close, "object-menu-close", "닫기", "Esc", &self.close, cx))
            .on_mouse_down_out(cx.listener(move |view, _, window, cx|
            {
                if view.name_menu.as_ref().is_some_and(|menu| menu.token == token)
                {
                    window.prevent_default();
                    cx.stop_propagation();
                    view.dismiss_name_menu(token, window, cx);
                }
            }))
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx|
            {
                let Some(menu) = view.name_menu.as_ref().filter(|menu| menu.token == token) else
                {
                    return;
                };
                let key = &event.keystroke;
                if key.key == "escape" || super::opens_menu(&key.key, key.modifiers)
                {
                    view.dismiss_name_menu(token, window, cx);
                }
                else if menu.rename.is_some() && ShortcutCommand::Rename.matches(current(cx).shortcuts, key)
                {
                    view.run_name_menu(token, Command::Rename, window, cx);
                }
                else
                {
                    let items = menu.rename.iter().chain([&menu.copy, &menu.close]).collect::<Vec<_>>();
                    let index = items.iter().position(|handle| handle.is_focused(window)).unwrap_or(0);
                    let Some(next) = destination(&key.key, key.modifiers.shift, index, items.len()) else
                    {
                        return;
                    };
                    items[next].focus(window, cx);
                }
                window.prevent_default();
                cx.stop_propagation();
            }));
        deferred(anchored().position(self.position).snap_to_window_with_margin(px(8.)).child(panel))
            .with_priority(2).into_any_element()
    }
}

impl Workspace
{
    /// @brief 같은 메뉴와 개정에서만 명령을 수행한다. 복사 이후에도 이전 도면 선택을 유지한다.
    fn run_name_menu(&mut self, token: Uuid, command: Command, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(menu) = self.name_menu.take_if(|menu| menu.token == token) else
        {
            return;
        };
        menu.origin.focus(window, cx);
        if menu.revision != self.project.head() || self.design_is_editing()
        {
            self.error = Some("편집 상태가 바뀌었습니다. 객체를 다시 확인하십시오.".to_owned());
            cx.notify();
            return;
        }
        match command
        {
            Command::Rename if menu.rename.is_some() =>
            {
                menu.target.rename(self, menu.origin, window, cx);
            }
            Command::Copy =>
            {
                super::super::identity::copy(menu.target.key().1, |item| cx.write_to_clipboard(item));
            }
            Command::Close | Command::Rename => {}
        }
        cx.notify();
    }
}

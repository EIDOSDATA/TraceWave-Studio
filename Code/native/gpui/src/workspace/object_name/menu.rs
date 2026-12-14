//! @brief 프로젝트 탐색과 객체 이름 목록에서 같은 대상과 복귀 초점을 사용하는 바로 가기 메뉴다.

use super::{Workspace, object_kind};
use crate::preferences::{ShortcutCommand, current};
use crate::workspace::FocusTarget;
use gpui::{AccessibleAction, Bounds, Context, Div, FocusHandle, KeyDownEvent, Modifiers, MouseButton,
    MouseDownEvent, Pixels, Point, Stateful, Subscription, Window, div, prelude::*};
use std::cell::Cell;
use std::rc::Rc;
use uuid::Uuid;

mod panel;
#[cfg(test)]
mod tests;

/// @brief 현재 도면 선택과 사용자가 메뉴를 연 행을 독립적으로 식별한다.
#[derive(Clone, Copy)]
pub(in crate::workspace) enum Target
{
    Tree(Uuid),
    List(&'static str, Uuid),
}

impl Target
{
    /// @brief 탐색에 표시하는 도체와 종류별 객체 목록에서 사용하는 코어 조회 키를 만든다.
    fn key(self) -> (&'static str, Uuid)
    {
        match self
        {
            Self::Tree(id) => ("geometry", id),
            Self::List(kind, id) => (kind, id),
        }
    }

    /// @brief 메뉴와 사용자 지정 이름 변경 단축키 모두 원래의 편집 검사를 재사용한다.
    fn rename(self, view: &mut Workspace, focus: FocusHandle, window: &mut Window, cx: &mut Context<Workspace>)
    {
        match self
        {
            Self::Tree(id) => view.rename_navigation_row(id, focus, window, cx),
            Self::List(kind, id) => view.open_object_name(kind, Some(id), focus, window, cx),
        }
    }
}

/// @brief Windows 메뉴 키와 Shift+F10만 받아 일반 F10이나 사용자 재지정 명령을 가로채지 않는다.
fn opens_menu(key: &str, modifiers: Modifiers) -> bool
{
    (key == "menu" && !modifiers.modified())
        || (key == "f10" && modifiers.shift && modifiers.number_of_modifiers() == 1)
}

/// @brief 포인터는 클릭 위치, 키보드와 보조 기술은 실제 배치된 행 아래에 메뉴를 연다.
pub(in crate::workspace) fn row(
    button: Stateful<Div>, target: Target, slot: &FocusTarget, cx: &mut Context<Workspace>,
) -> Div
{
    let bounds = Rc::new(Cell::new(None::<Bounds<Pixels>>));
    let anchor = bounds.clone();
    let focus = slot.handle();
    let opener = Rc::new(cx.listener(move |view, position: &Option<Point<Pixels>>, window, cx|
    {
        let position = (*position).or_else(|| anchor.get().map(|row| row.bottom_left()));
        if let Some(position) = position
        {
            view.open_name_menu(target, focus.clone(), position, window, cx);
        }
    }));
    let mouse = opener.clone();
    let keyboard = opener.clone();
    let direct = slot.handle();
    let row = button.aria_description("바로 가기 메뉴 · Shift+F10 또는 메뉴 키")
        .on_mouse_down(MouseButton::Right, move |event: &MouseDownEvent, window, cx|
        {
            window.prevent_default();
            cx.stop_propagation();
            mouse(&Some(event.position), window, cx);
        })
        .on_a11y_action(AccessibleAction::ShowContextMenu, move |_, window, cx| opener(&None, window, cx))
        .on_key_down(move |event: &KeyDownEvent, window, cx|
        {
            if opens_menu(&event.keystroke.key, event.keystroke.modifiers)
            {
                window.prevent_default();
                cx.stop_propagation();
                keyboard(&None, window, cx);
            }
        })
        .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx|
        {
            if ShortcutCommand::Rename.matches(current(cx).shortcuts, &event.keystroke)
            {
                target.rename(view, direct.clone(), window, cx);
                cx.stop_propagation();
            }
        }));
    div().min_w_0().child(slot.track(row)).on_children_prepainted(move |children, _, _|
    {
        bounds.set(children.first().copied());
    })
}

/// @brief 단일 진입마다 초점과 유효 개정을 고정한다. 이전 메뉴에서 지연된 동작은 다음 메뉴에 전달하지 않는다.
pub(in crate::workspace) struct NameMenu
{
    token: Uuid,
    revision: Uuid,
    target: Target,
    title: String,
    position: Point<Pixels>,
    origin: FocusHandle,
    scope: FocusHandle,
    rename: Option<FocusHandle>,
    copy: FocusHandle,
    close: FocusHandle,
    _blur: Subscription,
    _activation: Subscription,
}

impl Workspace
{
    /// @brief 실제로 읽을 수 있는 현재 개정의 객체만 메뉴에 표시하고 미저장 상태에서는 이름 변경을 보류한다.
    fn open_name_menu(
        &mut self, target: Target, origin: FocusHandle, position: Point<Pixels>,
        window: &mut Window, cx: &mut Context<Self>,
    )
    {
        if self.design_is_editing()
        {
            return;
        }
        let revision = self.project.head();
        let (kind, id) = target.key();
        let item = match self.project.desktop_rename_target(revision, kind, Some(id))
        {
            Ok(item) => item,
            Err(error) =>
            {
                self.error = Some(error.to_string());
                origin.focus(window, cx);
                cx.notify();
                return;
            }
        };
        let label = item["label"].as_str().unwrap_or("이름 없음");
        let kind_name = object_kind(kind).map_or("객체", |(_, text)| text);
        let token = Uuid::new_v4();
        let scope = cx.focus_handle().tab_stop(false);
        let blur = cx.on_focus_out(&scope, window, move |view, _, _, cx|
        {
            if view.name_menu.take_if(|menu| menu.token == token).is_some()
            {
                cx.notify();
            }
        });
        let activation = cx.observe_window_activation(window, move |view, window, cx|
        {
            if !window.is_window_active()
            {
                view.dismiss_name_menu(token, window, cx);
            }
        });
        let rename = (revision == self.project.saved_revision()).then(|| cx.focus_handle().tab_index(61).tab_stop(true));
        let copy = cx.focus_handle().tab_index(62).tab_stop(true);
        let close = cx.focus_handle().tab_index(63).tab_stop(true);
        let first = rename.as_ref().unwrap_or(&copy).clone();
        self.name_menu = Some(NameMenu
        {
            token, revision, target, title: format!("{kind_name} · {label}"), position,
            origin, scope, rename, copy, close, _blur: blur, _activation: activation,
        });
        first.focus(window, cx);
        cx.notify();
    }

    /// @brief Esc와 바깥 클릭은 편집 명령이나 선택 변경 없이 진입 행에 초점을 돌린다.
    fn dismiss_name_menu(&mut self, token: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(menu) = self.name_menu.take_if(|menu| menu.token == token)
        {
            menu.origin.focus(window, cx);
            cx.notify();
        }
    }
}

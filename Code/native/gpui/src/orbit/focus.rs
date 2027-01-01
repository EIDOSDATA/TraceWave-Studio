//! @brief 3D 보기의 레이어와 표시 속성을 함께 접거나 복원하고 조작 초점을 유지한다.

use super::*;
use crate::tool_icons::{Icon, hint, icon};
use crate::workspace::{f11_available, named_control_frame};
use controls::{Controls, action};
use gpui::{Div, KeyDownEvent};

impl OrbitView
{
    /// @brief 2D 도면과 같은 기호와 키 배정을 사용한다. 단면 입력 중에는 편집 패널을 유지한다.
    pub(super) fn focus_button(&self, targets: &Controls, cx: &mut Context<Workspace>) -> Div
    {
        let (id, title, glyph, help) = if self.focused
        {
            ("cad-restore-layout", "기본 배치로 복귀", Icon::Restore, "레이어와 표시 속성을 다시 엽니다.")
        }
        else
        {
            ("cad-focus-mode", "형상 집중", Icon::Focus, "양쪽 패널을 접습니다. 선택한 몸체와 시점은 유지합니다.")
        };
        let button = named_control_frame(id, title, 31).flex().items_center().gap_1().whitespace_nowrap()
            .text_size(px(13.)).text_color(rgb(0x20344c)).focus(|style| style.underline().bg(rgb(0xdceaf8)))
            .child(icon(glyph, cx)).child(title);
        let key = f11_available(crate::preferences::current(cx).shortcuts).then(|| "F11".to_owned());
        targets.layout.track(action(hint(button, title, help, key), cx, Workspace::switch_cad_focus))
    }
}

impl Workspace
{
    /// @brief 복원된 배치에서 여전히 유효한 몸체와 조작에만 초점을 돌려준다.
    fn switch_cad_focus(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.orbit && view.section.is_none()
            && let Some(targets) = &mut view.controls
        {
            view.pan = None;
            view.buttons.cancel_click();
            view.focused = !view.focused;
            let toggle = targets.layout.handle();
            if view.focused
            {
                targets.origin = window.focused(cx).filter(|origin| origin != &toggle).map(|origin|
                {
                    let specific = origin == targets.actions[2].handle() || origin == targets.body[2].handle();
                    (origin, specific.then_some(view.chosen).flatten())
                });
            }
            self.scroll.set_offset(Default::default());
            toggle.focus(window, cx);
            if !view.focused && let Some((origin, chosen)) = targets.origin.take()
            {
                cx.on_next_frame(window, move |workspace, window, cx|
                {
                    if toggle.is_focused(window) && origin.is_rendered(window)
                        && workspace.orbit.as_ref().is_some_and(|view| !view.focused && view.section.is_none()
                            && chosen.is_none_or(|body| view.chosen == Some(body)))
                    {
                        origin.focus(window, cx);
                    }
                });
            }
            cx.notify();
        }
    }

    /// @brief 사용자 지정 기능 키와 반복 입력은 처리하지 않는다.
    pub(crate) fn cad_focus_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        let key = &event.keystroke;
        if key.key == "f11" && !key.modifiers.modified() && !event.is_held
            && f11_available(crate::preferences::current(cx).shortcuts)
            && self.orbit.as_ref().is_some_and(|view| view.section.is_none())
        {
            self.switch_cad_focus(window, cx);
            cx.stop_propagation();
        }
    }
}

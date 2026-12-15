//! @brief 2D 작업의 보기만 전환하고 도면과 패널에서 공유하는 편집 상태를 유지한다.

use super::{FocusTarget, Pane, Workspace, named_control_frame};
use crate::tool_icons::{Icon, hint, icon};
use gpui::{AccessibleAction, Context, Div, FocusHandle, KeyDownEvent, Pixels, Point, Window, prelude::*, px, rgb};
use tracewave_core::DesktopShortcuts;

/// @brief 기본 배치와 집중 배치가 같은 단추 초점과 키보드 순서를 공유한다.
#[derive(Default)]
pub(super) struct BoardFocus
{
    pub(super) active: bool,
    toggle: Option<FocusTarget>,
    origin: Option<FocusHandle>,
    offset: Point<Pixels>,
}

/// @brief 사용자가 배정한 명령이 있으면 안내와 실제 키 처리 모두 기존 배정을 우선한다.
pub(crate) fn f11_available(keys: DesktopShortcuts) -> bool
{
    ![keys.region, keys.palette, keys.rename].contains(&11)
}

/// @brief 도면 밖의 작업이나 열린 편집 패널에서는 해당 작업의 입력과 복귀 경로를 유지한다.
fn allowed(pane: Pane, editing: bool, panel_open: bool) -> bool
{
    pane == Pane::Design && !editing && !panel_open
}

impl Workspace
{
    fn can_focus_board(&self) -> bool
    {
        let panel_open = self.port_view.is_some() || self.name_list.is_some()
            || self.pcb_import.is_some() || self.literature.is_some() || self.target_departure.is_some();
        allowed(self.pane, self.design_is_editing(), panel_open)
    }

    /// @brief 속성 입력이나 다른 작업으로 전환하면 숨겼던 패널을 먼저 복원한다.
    pub(super) fn prepare_board_focus(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.can_focus_board()
        {
            self.board_focus.active = false;
            self.board_focus.origin = None;
            return;
        }
        self.board_focus.toggle.get_or_insert_with(|| FocusTarget::new(32, window, cx));
    }

    /// @brief 드래그 중에는 좌표계를 바꾸지 않는다. 도면의 배율과 선택은 두 배치에서 동일하다.
    fn switch_board_focus(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.can_focus_board() || self.board_edit.is_dragging()
        {
            return;
        }
        if let Some(target) = &self.board_focus.toggle
        {
            if self.board_focus.active
            {
                self.scroll.set_offset(self.board_focus.offset);
                self.board_focus.active = false;
                self.board_focus.origin.take().unwrap_or_else(|| target.handle()).focus(window, cx);
            }
            else
            {
                self.board_focus.offset = self.scroll.offset();
                self.scroll.set_offset(Default::default());
                self.board_focus.origin = self.board_edit.focus.as_ref().filter(|focus| focus.is_focused(window)).cloned()
                    .or_else(|| self.drawing_tool_focus.as_ref().and_then(|tools| tools.focused(window)));
                self.board_focus.active = true;
                target.focus(window, cx);
            }
            cx.notify();
        }
    }

    /// @brief 기능 키를 길게 눌러도 한 번만 전환한다.
    pub(super) fn board_view_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        let stroke = &event.keystroke;
        if stroke.key != "f11" || stroke.modifiers.modified() || event.is_held
            || !f11_available(crate::preferences::current(cx).shortcuts) || !self.can_focus_board()
        {
            return;
        }
        self.switch_board_focus(window, cx);
        cx.stop_propagation();
    }

    /// @brief 도면 제목 옆에 표시하는 전환 명령은 현재 배치에서 이동할 목적지를 읽어 준다.
    pub(super) fn board_view_button(&self, cx: &mut Context<Self>) -> Option<Div>
    {
        if !self.can_focus_board()
        {
            return None;
        }
        let target = self.board_focus.toggle.as_ref()?;
        let (id, title, glyph, detail) = if self.board_focus.active
        {
            ("board-restore-layout", "기본 배치로 복귀", Icon::Restore, "프로젝트 탐색과 속성을 다시 표시합니다.")
        }
        else
        {
            ("board-focus-mode", "도면 집중", Icon::Focus, "탐색과 속성을 접어 도면을 넓힙니다. 선택과 확대율은 유지합니다.")
        };
        let key = f11_available(crate::preferences::current(cx).shortcuts).then(|| "F11".to_owned());
        let button = named_control_frame(id, title, 32).flex().items_center().gap_1().whitespace_nowrap()
            .text_size(px(13.)).text_color(rgb(0x20344c)).focus(|style| style.underline().bg(rgb(0xdceaf8)))
            .child(icon(glyph, cx)).child(title);
        let invoke = cx.listener(|view, _: &(), window, cx| view.switch_board_focus(window, cx));
        let button = hint(button, title, detail, key)
            .on_click(cx.listener(|view, _, window, cx| view.switch_board_focus(window, cx)))
            .on_a11y_action(AccessibleAction::Click, move |_, window, cx| invoke(&(), window, cx));
        Some(target.track(button).flex_none())
    }
}

#[cfg(test)]
mod tests
{
    use super::{DesktopShortcuts, Pane, allowed, f11_available};

    /// @brief 편집과 별도 검토 패널은 집중 전환으로 가릴 수 없다.
    #[test]
    fn editor_has_priority_over_focus()
    {
        assert!(allowed(Pane::Design, false, false));
        assert!(!allowed(Pane::Design, true, false));
        assert!(!allowed(Pane::Design, false, true));
        assert!(!allowed(Pane::Results, false, false));
    }

    /// @brief 기존 명령에 F11을 배정한 경우 단추만 제공한다.
    #[test]
    fn assigned_keys_have_priority()
    {
        let normal = DesktopShortcuts::default();
        assert!(f11_available(normal));
        assert!(!f11_available(DesktopShortcuts { region: 11, ..normal }));
        assert!(!f11_available(DesktopShortcuts { palette: 11, ..normal }));
        assert!(!f11_available(DesktopShortcuts { rename: 11, ..normal }));
    }
}

//! @brief 2D 작업의 보기만 전환하고 도면과 패널에서 공유하는 편집 상태를 유지한다.

use super::{FocusTarget, Pane, Workspace, board_tools};
use crate::tool_icons::{Icon, hint, icon};
use gpui::{AccessibleAction, Context, Div, FocusHandle, KeyDownEvent, Pixels, Point, Window, prelude::*, px, rgb};
use tracewave_core::DesktopShortcuts;
use uuid::Uuid;

/// @brief 기본 배치와 집중 배치가 같은 단추 초점과 키보드 순서를 공유한다.
#[derive(Default)]
pub(super) struct BoardFocus
{
    pub(super) active: bool,
    toggle: Option<FocusTarget>,
    origin: Option<(FocusHandle, Option<Uuid>)>,
    offset: Point<Pixels>,
    available: std::cell::Cell<Option<Pixels>>,
}

/// @brief 같은 탐색 행을 다른 도형이 쓰거나 창 폭이 달라져 사라진 탭으로 초점을 보내지 않는다.
fn restore_origin(before: Option<Uuid>, after: Option<Uuid>, rendered: bool, still_on_toggle: bool) -> bool
{
    before == after && rendered && still_on_toggle
}

/// @brief 스크롤하기 전 도면의 윗변에서 작업 영역 아래까지를 쓴다. 지나치게 낮은 창에서는 스크롤을 허용한다.
fn drawing_limit(bottom: Pixels, top: Pixels, offset: Pixels) -> Pixels
{
    (bottom - (top - offset) - px(3.)).max(px(100.))
}

impl BoardFocus
{
    /// @brief 글자 크기와 도구 줄바꿈이 결정된 뒤 도면이 하단 작업 표시를 침범하지 않게 한다.
    pub(super) fn fit_height(&self, requested: Pixels, area: Div, cx: &Context<Workspace>) -> (Pixels, Div)
    {
        let height = self.available.get().map_or(requested, |limit| requested.min(limit));
        let workspace = cx.weak_entity();
        let area = area.on_children_prepainted(move |children, window, cx|
        {
            let (Some(workspace), Some(drawing)) = (workspace.upgrade(), children.first()) else { return };
            let view = workspace.read(cx);
            let bounds = view.scroll.bounds();
            if bounds.size.height <= px(0.) { return; }
            let limit = drawing_limit(bounds.bottom(), drawing.top(), view.scroll.offset().y);
            let previous = view.board_focus.available.replace(Some(limit));
            if previous.is_none_or(|old| (old - limit).abs() > px(0.5)) && (height - requested.min(limit)).abs() > px(0.5)
            {
                window.on_next_frame(|window, _| window.refresh());
            }
        });
        (height, area)
    }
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
                target.focus(window, cx);
                if let Some((origin, subject)) = self.board_focus.origin.take()
                {
                    // 패널을 다시 그린 다음에만 유효한 행과 단추를 구별할 수 있다.
                    let toggle = target.handle();
                    cx.on_next_frame(window, move |view, window, cx|
                    {
                        if !view.board_focus.active && view.can_focus_board()
                            && restore_origin(subject, view.board_focus_subject(&origin),
                                origin.is_rendered(window), toggle.is_focused(window))
                        {
                            origin.focus(window, cx);
                        }
                    });
                }
            }
            else
            {
                self.board_focus.offset = self.scroll.offset();
                self.scroll.set_offset(Default::default());
                self.board_focus.origin = window.focused(cx).map(|focus|
                {
                    let subject = self.board_focus_subject(&focus);
                    (focus, subject)
                });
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
        let button = board_tools::panel_command(id, title, 32).flex().items_center().gap_1().whitespace_nowrap()
            .text_size(px(13.)).text_color(rgb(0x20344c))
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
    use super::{DesktopShortcuts, Pane, allowed, drawing_limit, f11_available, px, restore_origin};

    #[test]
    fn return_rejects_repurposed_rows_and_hidden_controls_without_stealing_focus()
    {
        let line = Some(uuid::Uuid::from_u128(58));
        let pad = Some(uuid::Uuid::from_u128(59));
        assert!(restore_origin(line, line, true, true));
        assert!(!restore_origin(line, pad, true, true));
        assert!(!restore_origin(line, None, true, true));
        assert!(!restore_origin(None, None, false, true));
        assert!(!restore_origin(None, None, true, false));
        assert!(restore_origin(None, None, true, true));
    }

    #[test]
    fn canvas_height_follows_the_dock_and_toolbar_but_not_manual_scrolling()
    {
        let limit = drawing_limit(px(600.), px(410.), px(0.));
        assert_eq!(limit, px(187.));
        assert_eq!(limit, drawing_limit(px(600.), px(280.), px(-130.)));
        assert_eq!(drawing_limit(px(600.), px(540.), px(0.)), px(100.));
    }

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

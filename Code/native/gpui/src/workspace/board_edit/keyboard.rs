//! @brief 도면에 직접 초점이 있을 때만 키보드로 기판 보기를 옮긴다.

use super::{BoardEdit, Pane, Workspace};
use crate::workspace::{focus_reveal, label};
use gpui::{BoxShadow, Context, Div, KeyDownEvent, Pixels, Point, Stateful, Window, point, prelude::*, px, rgb};

const KEY_HELP: &str = "방향키로 이동 · Home 전체 보기";

#[derive(Clone, Copy, Debug, PartialEq)]
enum ViewKey
{
    Pan(Point<Pixels>),
    Fit,
}

/// @brief 방향키가 가리키는 쪽으로 기판을 옮긴다. 보조 키 조합과 다른 명령은 원래 처리기에 남긴다.
fn view_key(key: &str, modified: bool) -> Option<ViewKey>
{
    if modified
    {
        return None;
    }
    let step = px(24.);
    let shift = match key
    {
        "left" => point(-step, px(0.)),
        "right" => point(step, px(0.)),
        "up" => point(px(0.), -step),
        "down" => point(px(0.), step),
        "home" => return Some(ViewKey::Fit),
        _ => return None,
    };
    Some(ViewKey::Pan(shift))
}

impl BoardEdit
{
    /// @brief 현재 키 입력을 받을 수 있는 도면만 안내 대상으로 삼는다.
    fn focused(&self, window: &Window) -> bool
    {
        self.focus.as_ref().is_some_and(|focus| focus.is_focused(window))
    }

    /// @brief 도면의 접근성 이름과 제목 옆에서 동일한 키 안내를 제공한다.
    pub(in crate::workspace) fn key_hint(
        &self, window: &Window, description: &mut String, coordinates: bool,
    ) -> Option<Stateful<Div>>
    {
        let keys = if coordinates
        {
            format!("숫자·부호로 X 입력 · {KEY_HELP}")
        }
        else
        {
            KEY_HELP.to_owned()
        };
        description.push_str(" · ");
        description.push_str(&keys);
        self.focused(window).then(|| label("board-view-keys", keys)
            .text_size(px(12.)).text_color(rgb(0x104c95)).ml_auto().min_w_0().truncate())
    }

    /// @brief 바깥쪽에 초점선을 더해 도면의 실제 크기와 끝점 좌표를 유지한다.
    pub(in crate::workspace) fn track_canvas(&self, board: Stateful<Div>, cx: &Context<Workspace>) -> Stateful<Div>
    {
        let Some(focus) = &self.focus else
        {
            return board;
        };
        let settings = crate::preferences::current(cx);
        let colors = crate::preferences::system_colors(settings);
        let color = rgb(colors.map_or(0x1464ce, |palette| palette.focus_border()));
        let spread = if settings.strong_input_focus || colors.is_some() { 3. } else { 1. };
        board.track_focus(focus).focus(move |style| style.border_color(color)
            .shadow(vec![BoxShadow::new(px(0.), px(0.), color.into()).spread_radius(px(spread))]))
    }
}

impl Workspace
{
    /// @brief 도구 모음 다음에 정지한다. 포인터로 끝점을 집는 동안에는 스크롤하지 않는다.
    pub(super) fn observe_board_focus(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let focus = self.board_edit.focus.get_or_insert_with(|| cx.focus_handle().tab_index(3).tab_stop(true));
        self.board_edit.reveal.get_or_insert_with(|| cx.on_focus(focus, window, |_, window, cx|
        {
            if window.last_input_was_keyboard()
            {
                cx.on_next_frame(window, |view, window, _|
                {
                    if view.pane == Pane::Design && view.board_edit.focused(window)
                        && !view.board_edit.is_dragging() && let Some(bounds) = view.board_bounds.get()
                    {
                        focus_reveal::reveal(&view.scroll, bounds, window);
                    }
                });
            }
            cx.notify();
        }));
    }

    /// @brief 고정된 도면 위의 미리보기만 전환한다. 클릭이나 놓기 전에는 저장하지 않는다.
    fn cycle_board_candidate(&mut self, cx: &mut Context<Self>) -> bool
    {
        let Some(drag) = self.board_edit.drag.as_mut() else
        {
            return self.cycle_drawing_cursor(cx);
        };
        let Some(input) = drag.preview.and_then(|preview| preview.cursor.next_candidate()) else
        {
            return false;
        };
        if self.board_bounds.get() != Some(drag.bounds) || !drag.bounds.contains(&input.position)
            || self.project.head() != drag.revision || self.selected != Some(drag.id)
            || !self.drawing.shows_entity(drag.id, &self.visibility)
        {
            self.cancel_board_drag(cx);
            return false;
        }
        let projection = self.viewport.projection(&self.drawing, drag.bounds);
        drag.preview = self.drawing.endpoint_preview(drag.id, drag.end, &projection, input, self.board_edit.snapping);
        drag.cycled = drag.preview.is_some_and(|preview| preview.cursor.next_candidate().is_some());
        cx.notify();
        true
    }

    /// @brief 도면 이동은 선택과 편집 초안을 바꾸지 않는다. 드래그를 시작한 좌표계는 놓기까지 고정한다.
    pub(in crate::workspace) fn board_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.pane != Pane::Design || !self.board_edit.focused(window)
        {
            return;
        }
        if self.type_geometry_coordinate(event, window, cx)
        {
            // @brief 같은 키가 새로 초점을 받은 X 입력란에 문자로 한 번 더 전달되지 않게 한다.
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        let stroke = &event.keystroke;
        if stroke.key == "space" && !stroke.modifiers.modified()
        {
            if !event.is_held && self.cycle_board_candidate(cx)
            {
                cx.stop_propagation();
            }
            return;
        }
        if let Some(command) = view_key(&stroke.key, stroke.modifiers.modified())
        {
            cx.stop_propagation();
            if self.board_edit.is_dragging()
            {
                return;
            }
            match command
            {
                ViewKey::Fit => self.fit_board(window, cx),
                ViewKey::Pan(delta) =>
                {
                    if let Some(bounds) = self.board_bounds.get()
                    {
                        self.clear_drawing_cursor(cx);
                        self.viewport.pan_by(&self.drawing, bounds, delta);
                        cx.notify();
                    }
                }
            }
        }
        else if stroke.key == "escape"
        {
            if event.is_held || stroke.modifiers.modified()
            {
                return;
            }
            if !self.cancel_port_terminal_pick(window, cx)
            {
                self.cancel_board_drag(cx);
                if !self.return_from_port_location(window, cx)
                {
                    self.cancel_geometry_draft(window, cx);
                }
            }
            cx.stop_propagation();
        }
        else if crate::preferences::ShortcutCommand::Rename.matches(crate::preferences::current(cx).shortcuts, stroke)
            && let (Some(id), Some(focus)) = (self.selected, self.board_edit.focus.clone())
        {
            self.open_object_name("geometry", Some(id), focus, window, cx);
            cx.stop_propagation();
        }
    }
}

#[cfg(test)]
mod tests
{
    use super::{ViewKey, point, px, view_key};

    /// @brief 도면 이동과 전체 보기만 받아들이고 탭·취소·보조 키 명령을 보존한다.
    #[test]
    fn only_plain_navigation_keys_move_the_board()
    {
        for (key, x, y) in [("left", -24., 0.), ("right", 24., 0.), ("up", 0., -24.), ("down", 0., 24.)]
        {
            assert_eq!(view_key(key, false), Some(ViewKey::Pan(point(px(x), px(y)))));
            assert_eq!(view_key(key, true), None);
        }
        assert_eq!(view_key("home", false), Some(ViewKey::Fit));
        assert_eq!(view_key("home", true), None);
        for key in ["tab", "space", "escape", "f2", "f11", "end", "enter"]
        {
            assert_eq!(view_key(key, false), None);
        }
    }
}

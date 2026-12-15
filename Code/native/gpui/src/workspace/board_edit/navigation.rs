//! @brief 기판 위의 세로 휠과 가운데 단추 이동을 도체 편집과 구별한다.

use super::{BoardEdit, Pane, Workspace};
use crate::board_scene::Coordinate;
use gpui::{Bounds, Context, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    ScrollDelta, ScrollEvent, ScrollSource, Window};

/// @brief 이동을 시작할 때의 도면 영역과 마우스 아래의 기판 좌표다.
#[derive(Clone, Copy)]
pub(super) struct Pan
{
    bounds: Bounds<Pixels>,
    anchor: Coordinate,
}

/// @brief 휠 한 번의 줄 수 설정과 무관하게 한 단계씩, 정밀 장치에서는 이동량에 비례해 확대한다.
fn wheel_steps(delta: ScrollDelta) -> Option<f64>
{
    let steps = match delta
    {
        ScrollDelta::Lines(lines) => f64::from(lines.y.clamp(-1.0, 1.0)),
        ScrollDelta::Pixels(pixels) => f64::from(pixels.y) / 96.0,
    };
    (steps.is_finite() && steps != 0.0).then_some(steps)
}

impl BoardEdit
{
    /// @brief 이동 중 커서를 바꾸되 도체 손잡이 이동과 구분한다.
    pub(in crate::workspace) fn is_panning(&self) -> bool
    {
        self.pan.is_some()
    }
}

impl Workspace
{
    /// @brief 기판 안의 세로 휠만 소비한다. 손잡이를 잡은 동안에는 기존 좌표계를 고정한다.
    pub(in crate::workspace) fn zoom_board_at_pointer(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if event.source != ScrollSource::Pointer || self.pane != Pane::Design || !window.is_window_active()
        {
            return;
        }
        let Some(steps) = wheel_steps(event.delta) else
        {
            return;
        };
        let Some(bounds) = self.board_bounds.get().filter(|bounds| bounds.contains(&event.position)) else
        {
            return;
        };
        cx.stop_propagation();
        if self.board_edit.is_dragging()
        {
            return;
        }
        self.viewport.zoom_at(&self.drawing, bounds, event.position, steps);
        self.draw_hover(event.position, cx);
        cx.notify();
    }

    /// @brief 키보드 초점과 현재 선택을 유지한 채 화면 이동만 시작한다.
    pub(in crate::workspace) fn begin_board_pan(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.press_board_button(event.button, cx)
            || self.pane != Pane::Design || !window.is_window_active() || self.board_edit.is_dragging()
        {
            return;
        }
        let Some(bounds) = self.board_bounds.get().filter(|bounds| bounds.contains(&event.position)) else
        {
            return;
        };
        let anchor = self.viewport.projection(&self.drawing, bounds).model(event.position);
        self.board_edit.pan = Some(Pan { bounds, anchor });
        self.clear_drawing_cursor(cx);
        cx.stop_propagation();
        cx.notify();
    }

    /// @brief 처음 잡은 기판 좌표를 따라가되 단추를 놓거나 캔버스가 바뀌면 마지막 유효 위치에 멈춘다.
    pub(super) fn move_board_pan(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        let Some(pan) = self.board_edit.pan else
        {
            return false;
        };
        if event.pressed_button != Some(MouseButton::Middle) || !window.is_window_active()
            || self.pane != Pane::Design || Some(pan.bounds) != self.board_bounds.get() || !pan.bounds.contains(&event.position)
        {
            self.stop_board_pan(cx);
            return true;
        }
        self.viewport.place_anchor(&self.drawing, pan.bounds, pan.anchor, event.position);
        cx.notify();
        true
    }

    /// @brief 놓기 이벤트에만 도착한 마지막 이동량도 반영한다.
    pub(in crate::workspace) fn end_board_pan(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        self.board_edit.buttons.release(event.button);
        if let Some(pan) = self.board_edit.pan
            && self.pane == Pane::Design && window.is_window_active()
            && Some(pan.bounds) == self.board_bounds.get() && pan.bounds.contains(&event.position)
        {
            self.viewport.place_anchor(&self.drawing, pan.bounds, pan.anchor, event.position);
            self.draw_hover(event.position, cx);
        }
        self.stop_board_pan(cx);
    }

    /// @brief 캔버스 이탈이나 단추 해제 시 화면 이동 상태만 해제한다.
    pub(in crate::workspace) fn stop_board_pan(&mut self, cx: &mut Context<Self>)
    {
        if self.board_edit.pan.take().is_some()
        {
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests
{
    use super::{ScrollDelta, wheel_steps};
    use gpui::{point, px};

    /// @brief 가로 휠은 무시하고 줄 단위와 정밀 스크롤의 방향을 보존한다.
    #[test]
    fn wheel_steps_match_vertical_input()
    {
        assert_eq!(wheel_steps(ScrollDelta::Lines(point(1., 0.))), None);
        assert_eq!(wheel_steps(ScrollDelta::Lines(point(0., 3.))), Some(1.));
        assert_eq!(wheel_steps(ScrollDelta::Lines(point(0., -3.))), Some(-1.));
        assert_eq!(wheel_steps(ScrollDelta::Pixels(point(px(0.), px(48.)))), Some(0.5));
    }
}

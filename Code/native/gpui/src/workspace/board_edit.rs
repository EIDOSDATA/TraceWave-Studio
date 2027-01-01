//! @brief 기판의 끝점 드래그 동안 원본을 유지하고 놓을 때 코어 편집을 한 번 확정한다.

use gpui::{Context, FocusHandle, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Subscription, Window};
use serde_json::json;
use uuid::Uuid;

use crate::board_scene::{Coordinate, EndpointPreview, SnapPointer};
use super::{Pane, Workspace};

mod buttons;
mod drag;
mod feedback;
mod keyboard;
mod navigation;
#[cfg(test)]
mod tests;

use drag::Drag;

struct CheckedPoint
{
    revision: Uuid,
    entity: Uuid,
    point: Coordinate,
}

#[derive(Default)]
pub(super) struct BoardEdit
{
    pub(super) snapping: bool,
    pub(super) focus: Option<FocusHandle>,
    activation: Option<Subscription>,
    reveal: Option<Subscription>,
    buttons: buttons::Buttons,
    drag: Option<Drag>,
    pan: Option<navigation::Pan>,
    checked_point: Option<CheckedPoint>,
}

impl BoardEdit
{
    /// @brief 좌표 변환이 시작된 뒤 마우스를 놓기 전에는 도면 배치를 바꾸지 않는다.
    pub(super) fn is_dragging(&self) -> bool
    {
        self.drag.is_some() || self.is_panning()
    }

    /// @brief 표시 중인 검사 도체와 같은 개정의 실제 검증 좌표를 돌려준다.
    pub(super) fn checked_location(&self, revision: Uuid, selected: Option<Uuid>) -> Option<Coordinate>
    {
        let checked = self.checked_point.as_ref()?;
        (checked.revision == revision && Some(checked.entity) == selected).then_some(checked.point)
    }

    /// @brief 검사 결과에서 넘겨받은 위치는 해당 개정과 도체에 한해서 표시한다.
    pub(super) fn mark_checked_location(&mut self, revision: Uuid, entity: Uuid, point: Option<Coordinate>)
    {
        self.checked_point = point.map(|point| CheckedPoint { revision, entity, point });
    }

    /// @brief 직접 도체를 선택하면 이전 검사 표식만 해제한다.
    pub(super) fn clear_checked_location(&mut self)
    {
        self.checked_point = None;
    }

    /// @brief 현재 선택한 도체만 임시 미리보기로 그린다.
    pub(super) fn preview(&self, selected: Uuid) -> Option<EndpointPreview>
    {
        self.drag.as_ref().filter(|drag| drag.id == selected).and_then(|drag| drag.preview)
    }

    /// @brief 취소와 확정에서 같은 요청을 한 번만 꺼낸다. 늦게 도착한 놓기 이벤트는 무시한다.
    fn take_drag(&mut self) -> Option<Drag>
    {
        self.drag.take()
    }

    /// @brief 원래 위치를 고른 경우에는 저장 명령이나 영수증을 만들지 않는다.
    fn endpoint_request(drag: &Drag, preview: EndpointPreview) -> Option<serde_json::Value>
    {
        preview.changes_geometry().then(|| json!({ "id": drag.id, "endpoint": drag.end.key(), "point": preview.target }))
    }
}

impl Workspace
{
    /// @brief 창 전환으로 캡처를 잃으면 두 캔버스의 단추 상태와 미확정 동작만 해제한다.
    pub(super) fn observe_canvas_window(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.observe_board_focus(window, cx);
        self.board_edit.activation.get_or_insert_with(|| cx.observe_window_activation(window, |view, window, cx|
        {
            if !window.is_window_active()
            {
                if let Some(orbit) = &mut view.orbit && orbit.reset_pointer()
                {
                    cx.notify();
                }
                view.board_edit.buttons = buttons::Buttons::default();
                view.cancel_board_drag(cx);
                view.clear_drawing_cursor(cx);
            }
        }));
    }

    /// @brief Esc와 캔버스 바깥 놓기, 도구 변경, 창 전환은 개정과 영수증을 만들지 않는다.
    pub(super) fn cancel_board_drag(&mut self, cx: &mut Context<Self>)
    {
        self.stop_board_pan(cx);
        if self.board_edit.take_drag().is_some()
        {
            cx.notify();
        }
    }

    /// @brief 활성 캔버스에서 현재 저장 개정의 편집 가능한 손잡이를 누른 경우만 시작한다.
    pub(super) fn begin_board_drag(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.press_board_button(event.button, cx)
        {
            return;
        }
        self.cancel_board_drag(cx);
        if !window.is_window_active() || self.pane != Pane::Design || self.design_is_editing()
        {
            return;
        }
        let Some(bounds) = self.board_bounds.get().filter(|bounds| bounds.contains(&event.position)) else
        {
            return;
        };
        self.board_edit.clear_checked_location();
        let projection = self.viewport.projection(&self.drawing, bounds);
        let position = event.position;
        let revision = self.project.saved_revision();
        if self.project.head() == revision
            && let Some(id) = self.selected
            && self.drawing.shows_entity(id, &self.visibility)
            && let Some(end) = self.drawing.endpoint_at(id, &projection, position)
        {
            self.board_edit.drag = Some(Drag::new(id, end, revision, bounds, position));
        }
        else
        {
            self.selected = self.drawing.entity_at(&projection, position, &self.visibility);
            if self.selected.is_some()
            {
                self.compact_design.show_properties();
            }
        }
        if self.selected.is_some() && let Some(focus) = &self.board_edit.focus
        {
            focus.focus(window, cx);
        }
        cx.notify();
    }

    /// @brief 좌표를 다시 계산할 때도 입력을 시작한 도면과 같은 위치와 크기여야 한다.
    pub(super) fn move_board_drag(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.move_board_pan(event, window, cx)
        {
            return;
        }
        if self.geometry_draft.is_some()
        {
            self.draw_hover(event.position, cx);
            return;
        }
        if !event.dragging() || !window.is_window_active()
        {
            self.cancel_board_drag(cx);
            return;
        }
        let Some(drag) = self.board_edit.drag.as_mut() else
        {
            return;
        };
        if Some(drag.bounds) != self.board_bounds.get()
        {
            self.cancel_board_drag(cx);
            return;
        }
        let projection = self.viewport.projection(&self.drawing, drag.bounds);
        if drag.position != event.position
        {
            drag.cycled = false;
        }
        drag.position = event.position;
        let input = SnapPointer::at(event.position, drag.preview.map(|preview| preview.cursor));
        drag.preview = self.drawing.endpoint_preview(drag.id, drag.end, &projection, input, self.board_edit.snapping);
        cx.notify();
    }

    /// @brief 캔버스·선택·개정과 초점을 다시 확인하고 미리보기와 같은 스냅 계산으로 확정한다.
    pub(super) fn end_board_drag(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        self.board_edit.buttons.release(event.button);
        let Some(drag) = self.board_edit.take_drag() else
        {
            return;
        };
        cx.notify();
        let active = window.is_window_active() && self.board_edit.focus.as_ref().is_some_and(|focus| focus.is_focused(window));
        if !drag.can_finish(active, self.board_bounds.get(), event.position, self.project.head())
            || self.project.saved_revision() != drag.revision || self.pane != Pane::Design || self.design_is_editing()
            || self.selected != Some(drag.id) || !self.drawing.shows_entity(drag.id, &self.visibility)
        {
            return;
        }
        let projection = self.viewport.projection(&self.drawing, drag.bounds);
        let input = SnapPointer::at(event.position, drag.preview.map(|preview| preview.cursor));
        let Some(preview) = self.drawing.endpoint_preview(drag.id, drag.end, &projection, input, self.board_edit.snapping) else
        {
            return;
        };
        let Some(values) = BoardEdit::endpoint_request(&drag, preview) else
        {
            return;
        };
        self.error = self.project.apply_canvas_edit(drag.revision, Uuid::new_v4(), "move_endpoint", &values)
            .and_then(|_| self.finish_edit()).err().map(|error| error.to_string());
    }
}

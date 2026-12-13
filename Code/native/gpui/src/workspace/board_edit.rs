//! @brief 기판의 끝점 드래그 동안 원본을 유지하고 놓을 때 코어 편집을 한 번 확정한다.

use gpui::{Context, FocusHandle, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Subscription, Window};
use serde_json::json;
use uuid::Uuid;

use crate::board_scene::{Coordinate, Endpoint, EndpointPreview};
use super::{Pane, Workspace};

struct Drag
{
    id: Uuid,
    end: Endpoint,
    revision: Uuid,
    origin: Point<Pixels>,
    preview: Option<EndpointPreview>,
}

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
    drag: Option<Drag>,
    checked_point: Option<CheckedPoint>,
}

impl BoardEdit
{
    /// @brief 좌표 변환이 시작된 뒤 마우스를 놓기 전에는 도면 배치를 바꾸지 않는다.
    pub(super) fn is_dragging(&self) -> bool
    {
        self.drag.is_some()
    }

    /// @brief 표시 중인 검사 도체와 같은 개정의 실제 검증 좌표를 돌려준다.
    pub(super) fn checked_location(&self, revision: Uuid, selected: Option<Uuid>) -> Option<Coordinate>
    {
        let checked = self.checked_point.as_ref()?;
        (checked.revision == revision && Some(checked.entity) == selected).then_some(checked.point)
    }

    pub(super) fn mark_checked_location(&mut self, revision: Uuid, entity: Uuid, point: Option<Coordinate>)
    {
        self.checked_point = point.map(|point| CheckedPoint { revision, entity, point });
    }

    pub(super) fn clear_checked_location(&mut self)
    {
        self.checked_point = None;
    }

    pub(super) fn preview(&self, selected: Uuid) -> Option<EndpointPreview>
    {
        self.drag.as_ref().filter(|drag| drag.id == selected).and_then(|drag| drag.preview)
    }

    pub(super) fn status(&self) -> Option<String>
    {
        let drag = self.drag.as_ref()?;
        let target = drag.preview.map_or_else(|| "이동할 위치를 지정하십시오.".to_owned(), EndpointPreview::description);
        Some(format!("{} 편집 · {target}", drag.end.label()))
    }
}

impl Workspace
{
    /// @brief 창 비활성화로 포인터 캡처를 잃으면 미확정 보드 편집을 폐기한다.
    pub(super) fn observe_board_window(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.board_edit.focus.get_or_insert_with(|| cx.focus_handle().tab_stop(false));
        self.board_edit.activation.get_or_insert_with(|| cx.observe_window_activation(window, |view, window, cx| {
            if !window.is_window_active()
            {
                view.cancel_board_drag(cx);
            }
        }));
    }

    pub(super) fn cancel_board_drag(&mut self, cx: &mut Context<Self>)
    {
        if self.board_edit.drag.take().is_some()
        {
            cx.notify();
        }
    }

    pub(super) fn begin_board_drag(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>)
    {
        self.cancel_board_drag(cx);
        self.board_edit.clear_checked_location();
        if self.geometry_draft.is_some() || self.geometry_properties.is_some() || self.object_name.is_some()
            || self.port_view.as_ref().is_some_and(super::port_view::PortView::editing)
        {
            return;
        }
        let Some(bounds) = self.board_bounds.get() else
        {
            return;
        };
        let projection = self.drawing.projection(bounds, self.zoom);
        let position = event.position;
        let revision = self.project.saved_revision();
        if self.project.head() == revision
            && let Some(id) = self.selected
            && self.drawing.shows_entity(id, &self.visibility)
            && let Some(end) = self.drawing.endpoint_at(id, &projection, position)
        {
            self.board_edit.drag = Some(Drag { id, end, revision, origin: position, preview: None });
            if let Some(focus) = &self.board_edit.focus
            {
                focus.focus(window, cx);
            }
        }
        else
        {
            self.selected = self.drawing.entity_at(&projection, position, &self.visibility);
            if self.selected.is_some()
            {
                self.compact_design.show_properties();
                if let Some(focus) = &self.board_edit.focus
                {
                    focus.focus(window, cx);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn move_board_drag(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>)
    {
        if self.geometry_draft.is_some()
        {
            self.draw_hover(event.position, cx);
            return;
        }
        if !event.dragging()
        {
            self.cancel_board_drag(cx);
            return;
        }
        let (Some(drag), Some(bounds)) = (self.board_edit.drag.as_mut(), self.board_bounds.get()) else
        {
            return;
        };
        let projection = self.drawing.projection(bounds, self.zoom);
        drag.preview = self.drawing.endpoint_preview(drag.id, drag.end, &projection, event.position, self.board_edit.snapping);
        cx.notify();
    }

    pub(super) fn end_board_drag(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>)
    {
        let Some(drag) = self.board_edit.drag.take() else
        {
            return;
        };
        cx.notify();
        let Some(bounds) = self.board_bounds.get().filter(|bounds| bounds.contains(&event.position)) else
        {
            return;
        };
        let displacement = event.position - drag.origin;
        if f64::from(displacement.x).hypot(f64::from(displacement.y)) < 2.0 || self.pane != Pane::Design ||
            self.selected != Some(drag.id) || !self.drawing.shows_entity(drag.id, &self.visibility)
        {
            return;
        }
        let projection = self.drawing.projection(bounds, self.zoom);
        let Some(preview) = self.drawing.endpoint_preview(drag.id, drag.end, &projection, event.position, self.board_edit.snapping) else
        {
            return;
        };
        let values = json!({"id":drag.id,"endpoint":drag.end.key(),"point":preview.target});
        self.error = self.project.apply_canvas_edit(drag.revision, Uuid::new_v4(), "move_endpoint", &values)
            .and_then(|_| self.finish_edit()).err().map(|error| error.to_string());
    }
}

//! @brief 선택, 도형 생성 및 표시 변경을 같은 조건에서 실행하고 입력 중인 단위와 초안을 보존한다.

use super::{Tool, Workspace};
use gpui::{Context, Window};
use tracewave_core::LengthDisplayUnit;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action
{
    Select,
    Create(Tool),
    Coordinates,
    Fit,
    Larger,
    Smaller,
    Snap,
    Unit,
}

/// @brief 화면의 현재 단위만 순환한다. 저장 개정의 길이 단위와 직접 입력 도체의 단위는 바꾸지 않는다.
fn next_unit(unit: LengthDisplayUnit) -> LengthDisplayUnit
{
    let choices = LengthDisplayUnit::CHOICES;
    let index = choices.iter().position(|value| *value == unit).unwrap_or_default();
    choices[(index + 1) % choices.len()]
}

/// @brief 전체 보기의 기준 배율과 확대·축소 한도를 캔버스의 실제 배율에 적용한다.
fn magnification(current: f64, action: Action) -> f64
{
    match action
    {
        Action::Fit => 1.0,
        Action::Larger => (current * 1.25).min(16.0),
        Action::Smaller => (current / 1.25).max(0.25),
        _ => current,
    }
}

impl Workspace
{
    /// @brief 편집 중에 남은 접근성 요청도 현재 작업과 입력 가능 상태를 다시 확인한다.
    pub(super) fn can_use_tool(&self, action: Action) -> bool
    {
        let editing = self.design_is_editing();
        let saved = self.project.head() == self.project.saved_revision();
        let board = self.drawing.has_board();
        let layers = !self.drawing.layers.is_empty();
        match action
        {
            Action::Select | Action::Unit => !editing,
            Action::Create(_) => !editing && saved && board && layers,
            Action::Coordinates =>
            {
                self.geometry_draft.as_ref().is_some_and(|draft| draft.can_input_point())
                    || (!editing && saved && self.port_view.is_none() && self.selected.is_some_and(|id|
                    {
                        self.drawing.shows_entity(id, &self.visibility) && self.drawing.has_editable_endpoint(id)
                    }))
            }
            Action::Snap => (board || layers) && self.geometry_properties.is_none(),
            Action::Fit | Action::Larger | Action::Smaller => true,
        }
    }

    /// @brief 점 추가는 생성 초안에, 기존 도체 좌표는 같은 속성 편집기에 연결한다.
    fn enter_coordinates(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.geometry_draft.is_some()
        {
            self.focus_geometry_coordinates(window, cx);
            return;
        }
        let origin = self.drawing_tool_focus.as_ref().map(|toolbar| (toolbar.coordinates(), self.scroll.offset()));
        self.open_geometry_properties(window, cx);
        if let Some(editor) = &mut self.geometry_properties
        {
            editor.coordinate_origin = origin;
        }
        if let Some(focus) = self.geometry_properties.as_ref().and_then(|editor| editor.coordinate_focus(cx))
        {
            focus.focus(window, cx);
        }
    }

    /// @brief 이미 보인 스냅 미리보기가 변경된 격자나 배율로 확정되지 않도록 먼저 지운다.
    pub(super) fn apply_tool(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.pane != super::Pane::Design || !self.can_use_tool(action)
        {
            return;
        }
        self.cancel_board_drag(cx);
        self.clear_drawing_cursor(cx);
        match action
        {
            Action::Select =>
            {
                self.board_edit.clear_checked_location();
                self.selected = self.drawing.next_visible_entity(self.selected, &self.visibility);
                if self.selected.is_some()
                {
                    self.compact_design.show_properties();
                }
            }
            Action::Create(tool) => self.begin_geometry_draft(tool, window, cx),
            Action::Coordinates => self.enter_coordinates(window, cx),
            Action::Fit | Action::Larger | Action::Smaller => self.zoom = magnification(self.zoom, action),
            Action::Snap => self.board_edit.snapping = !self.board_edit.snapping,
            Action::Unit => self.length_unit = next_unit(self.length_unit),
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests
{
    use super::{Action, LengthDisplayUnit, magnification, next_unit};

    /// @brief 도면과 새 점 입력에서 같은 1 mm가 화면 단위에 관계없이 같은 위치를 가리킨다.
    #[test]
    fn view_cycle_preserves_the_drawing_coordinate()
    {
        let mut unit = LengthDisplayUnit::Millimeter;
        for expected in [1000.0, 0.001, 1.0]
        {
            unit = next_unit(unit);
            let shown = unit.from_mm(1.0);
            assert!((shown - expected).abs() < 1e-9);
            assert!((unit.to_mm(shown) - 1.0).abs() < 1e-12);
        }
        assert!(unit == LengthDisplayUnit::Millimeter);
    }

    /// @brief 전체 보기는 항상 같은 배율로 돌아오며 다른 도구에는 배율 변화가 없다.
    #[test]
    fn zoom_stays_in_bounds_and_fit_restores_one()
    {
        let mut scale = 1.0;
        for _ in 0..24
        {
            scale = magnification(scale, Action::Larger);
        }
        assert_eq!(scale, 16.0);
        assert_eq!(magnification(scale, Action::Snap), scale);
        for _ in 0..24
        {
            scale = magnification(scale, Action::Smaller);
        }
        assert_eq!(scale, 0.25);
        assert_eq!(magnification(scale, Action::Fit), 1.0);
        assert_eq!(magnification(magnification(1.0, Action::Larger), Action::Smaller), 1.0);
    }
}

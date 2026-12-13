//! @brief 봉인 메시의 절단 위치를 편집하고 선택한 쪽의 화면 삼각형을 계산한다.

use super::{Envelope, OrbitView, Vertex};
use crate::{note::Note, workspace::{Workspace, control, label, layer_control}};
use gpui::{Context, Div, Entity, Role, div, prelude::*, px, rgb};

#[derive(Clone, Copy)]
enum Axis
{
    X,
    Y,
    Z,
}

impl Axis
{
    fn index(self) -> usize
    {
        match self
        {
            Self::X => 0,
            Self::Y => 1,
            Self::Z => 2,
        }
    }

    fn title(self) -> &'static str
    {
        match self
        {
            Self::X => "X축",
            Self::Y => "Y축",
            Self::Z => "Z축",
        }
    }
}

/// @brief 직교 좌표축의 물리 위치와 표시할 방향이다.
#[derive(Clone, Copy)]
pub(super) struct Plane
{
    axis: Axis,
    position: f64,
    keep_high: bool,
}

impl Plane
{
    fn distance(self, vertex: &[f64; 3]) -> f64
    {
        let distance = vertex[self.axis.index()] - self.position;
        if self.keep_high { distance } else { -distance }
    }

    pub(super) fn contains(self, vertex: &[f64; 3]) -> bool
    {
        self.distance(vertex) >= 0.0
    }

    /// @brief 절단면에 닿는 점과 선은 면적을 차지하는 삼각형으로 세지 않는다.
    pub(super) fn retains(self, vertices: [[f64; 3]; 3]) -> bool
    {
        vertices.iter().any(|vertex| self.distance(vertex) > 0.)
            || vertices.iter().all(|vertex| self.contains(vertex))
    }

    /// @brief 삼각형을 절단한 정점과 평면을 가로지르는 두 점을 화면 좌표로 반환한다.
    pub(super) fn clip(self, positions: [[f64; 3]; 3], screen: [Vertex; 3]) -> Polygon
    {
        let distances = positions.map(|vertex| self.distance(&vertex));
        let mut points = [screen[0]; 4];
        let mut size = 0;
        let mut crossing = [screen[0]; 2];
        let mut crossing_count = 0;
        for end in 0..3
        {
            let start = (end + 2) % 3;
            let before = distances[start];
            let after = distances[end];
            if (before < 0.0 && after > 0.0) || (before > 0.0 && after < 0.0)
            {
                let vertex = interpolate(screen[start], screen[end], before / (before - after));
                points[size] = vertex;
                size += 1;
                crossing[crossing_count] = vertex;
                crossing_count += 1;
            }
            if after >= 0.0
            {
                points[size] = screen[end];
                size += 1;
            }
            if after == 0.0 && distances.iter().any(|value| *value < 0.0)
                && distances.iter().any(|value| *value > 0.0)
            {
                crossing[crossing_count] = screen[end];
                crossing_count += 1;
            }
        }
        Polygon { points, size, cut_line: (crossing_count == 2).then_some(crossing) }
    }
}

pub(super) struct Polygon
{
    pub(super) points: [Vertex; 4],
    pub(super) size: usize,
    pub(super) cut_line: Option<[Vertex; 2]>,
}

fn interpolate(start: Vertex, end: Vertex, t: f64) -> Vertex
{
    Vertex {
        x: start.x + (end.x - start.x) * t,
        y: start.y + (end.y - start.y) * t,
        depth: start.depth + (end.depth - start.depth) * t,
    }
}

/// @brief 표시 전용 절단의 편집값과 마지막 적용값을 함께 보관한다.
pub(super) struct SectionView
{
    plane: Plane,
    preview: bool,
    input: Entity<Note>,
    error: Option<String>,
}

impl SectionView
{
    pub(super) fn new(envelope: Envelope, cx: &mut Context<Workspace>) -> Self
    {
        let axis = Axis::Y;
        let position = envelope.center[axis.index()];
        let input = cx.new(|cx| Note::new("cad-section-position", "절단 위치 (mm)", cx)
            .with_tab_index(63).with_value(position.to_string()));
        Self { plane: Plane { axis, position, keep_high: true }, preview: false, input, error: None }
    }

    pub(super) fn plane(&self) -> Option<Plane>
    {
        self.preview.then_some(self.plane)
    }

    pub(super) fn render(&self, envelope: Envelope, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let axis = self.plane.axis.index();
        let limits = format!("{} 위치 {:.6} mm · 범위 {:.6} ~ {:.6} mm",
            self.plane.axis.title(), self.plane.position, envelope.low[axis], envelope.high[axis]);
        div().id("cad-section-controls").role(Role::Group).aria_label("절단평면")
            .w_full().flex().flex_col().gap_1()
            .child(div().flex().flex_wrap().items_center().gap_2()
                .children([(Axis::X, "cad-section-x"), (Axis::Y, "cad-section-y"), (Axis::Z, "cad-section-z")]
                    .into_iter().enumerate().map(|(index, (axis, id))| {
                        let selected = self.plane.axis.index() == index;
                        control(id, axis.title(), 60 + index as isize).aria_selected(selected)
                            .when(selected, |button| button.bg(rgb(0xdceaf8)))
                            .on_click(cx.listener(move |view, _, _, cx| view.change_section_axis(axis, cx)))
                    }))
                .child(div().w(px(180.)).child(self.input.clone()))
                .child(control("cad-section-apply", "위치 적용", 64)
                    .on_click(cx.listener(|view, _, window, cx| {
                        if let Some(orbit) = &mut view.orbit
                        {
                            orbit.apply_section_position(window, cx);
                        }
                    })))
                .child(control("cad-section-low", "작은 좌표 쪽 유지", 65).aria_selected(!self.plane.keep_high)
                    .when(!self.plane.keep_high, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(|view, _, _, cx| view.change_section_side(false, cx))))
                .child(control("cad-section-high", "큰 좌표 쪽 유지", 66).aria_selected(self.plane.keep_high)
                    .when(self.plane.keep_high, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(|view, _, _, cx| view.change_section_side(true, cx))))
                .child(layer_control("cad-section-preview".into(), "절단 미리보기", self.preview, 67)
                    .on_click(cx.listener(|view, _, _, cx| view.toggle_section_preview(cx)))))
            .child(label("cad-section-plane", limits))
            .when_some(self.error.clone(), |panel, error| panel.child(div().id("cad-section-error")
                .role(Role::Alert).aria_label(error.clone()).child(error)))
    }
}

impl Workspace
{
    fn change_section_axis(&mut self, axis: Axis, cx: &mut Context<Self>)
    {
        if let Some(orbit) = &mut self.orbit
        {
            let position = orbit.envelope.center[axis.index()];
            if let Some(section) = &mut orbit.section
            {
                section.plane.axis = axis;
                section.plane.position = position;
                section.error = None;
                section.input.update(cx, |note, cx| note.replace_value(&position.to_string(), cx));
                orbit.refresh_section(cx);
            }
        }
    }

    fn change_section_side(&mut self, keep_high: bool, cx: &mut Context<Self>)
    {
        if let Some(orbit) = &mut self.orbit
        {
            if let Some(section) = &mut orbit.section
            {
                section.plane.keep_high = keep_high;
                orbit.refresh_section(cx);
            }
        }
    }

    fn toggle_section_preview(&mut self, cx: &mut Context<Self>)
    {
        if let Some(orbit) = &mut self.orbit
        {
            if let Some(section) = &mut orbit.section
            {
                section.preview = !section.preview;
                orbit.refresh_section(cx);
            }
        }
    }
}

impl OrbitView
{
    fn apply_section_position(&mut self, window: &mut gpui::Window, cx: &mut Context<Workspace>)
    {
        let Some(section) = &mut self.section else
        {
            return;
        };
        let axis = section.plane.axis.index();
        let (low, high) = (self.envelope.low[axis], self.envelope.high[axis]);
        let input = section.input.read(cx);
        let position = input.committed_value().and_then(|value| value.trim().parse::<f64>().ok())
            .filter(|value| value.is_finite() && (low..=high).contains(value));
        if let Some(position) = position
        {
            section.plane.position = position;
            section.error = None;
            self.refresh_section(cx);
        }
        else
        {
            section.error = Some(format!("절단 위치를 {low:.6}에서 {high:.6} mm 사이의 숫자로 입력하십시오."));
            let focus = input.focus.clone();
            focus.focus(window, cx);
            cx.notify();
        }
    }

    pub(super) fn refresh_section(&mut self, cx: &mut Context<Workspace>)
    {
        self.select(None);
        *self.frame.borrow_mut() = None;
        cx.notify();
    }
}


#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn oriented_cut_keeps_only_requested_side_and_preserves_plane_vertices()
    {
        let source = [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]];
        let screen = source.map(|[x, y, depth]| Vertex { x, y, depth });
        let right = Plane { axis: Axis::X, position: 0.0, keep_high: true }.clip(source, screen);
        let left = Plane { axis: Axis::X, position: 0.0, keep_high: false }.clip(source, screen);
        assert_eq!(right.size, 3);
        assert_eq!(left.size, 3);
        assert!(right.points[..right.size].iter().all(|vertex| vertex.x >= 0.0));
        assert!(left.points[..left.size].iter().all(|vertex| vertex.x <= 0.0));
        for cut in [right.cut_line.unwrap(), left.cut_line.unwrap()]
        {
            assert!(cut.iter().all(|vertex| vertex.x == 0.0));
            assert_eq!((cut[0].y - cut[1].y).abs(), 1.0);
        }

        let shifted = [[-1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [2.0, 0.0, 0.0]];
        let screen = shifted.map(|[x, y, depth]| Vertex { x, y, depth });
        assert_eq!(Plane { axis: Axis::X, position: 0.0, keep_high: true }.clip(shifted, screen).size, 4);
        assert_eq!(Plane { axis: Axis::Z, position: 0.0, keep_high: true }.clip(shifted, screen).size, 3);
        assert_eq!(Plane { axis: Axis::Z, position: 1.0, keep_high: true }.clip(shifted, screen).size, 0);
    }
}

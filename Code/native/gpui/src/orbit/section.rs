//! @brief 봉인 메시의 절단 위치를 편집하고 선택한 쪽의 화면 삼각형을 계산한다.

use super::{Envelope, OrbitView, Vertex};
use crate::{note::Note, workspace::{Workspace, control, label, layer_control}};
use gpui::{Context, Div, Entity, Role, Subscription, Window, div, prelude::*, px, rgb};
use crate::workspace::FocusTarget;

mod guide;
mod input;
mod layout;
mod stroke;

pub(super) use stroke::SectionStroke;

#[derive(Clone, Copy, PartialEq, Eq)]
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
        if self.keep_high
        {
            distance
        }
        else
        {
            -distance
        }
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
            if after == 0.0 && distances.iter().any(|value| *value > 0.0)
                && (distances.iter().any(|value| *value < 0.0)
                    || distances.iter().filter(|value| **value == 0.0).count() == 2)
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

/// @brief 세 축별 위치와 미적용 원문을 독립적으로 보관한다.
pub(super) struct SectionView
{
    visit: input::AxisVisit,
    positions: [f64; 3],
    keep_high: bool,
    preview: bool,
    inputs: [input::Position; 3],
    buttons: [FocusTarget; 8],
}

impl SectionView
{
    /// @brief 처음에는 Y축의 가운데를 표시하고 메시를 자르지 않는다.
    fn new(envelope: Envelope, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let orders = [60, 61, 62, 64, 65, 66, 67, 68];
        Self
        {
            visit: input::AxisVisit::new(Axis::Y),
            positions: envelope.center,
            keep_high: true,
            preview: false,
            inputs: std::array::from_fn(|i| input::Position::new(i, envelope.center[i], window, cx)),
            buttons: orders.map(|order| FocusTarget::new(order, window, cx)),
        }
    }

    fn applied(&self) -> Plane
    {
        let axis = self.visit.axis;
        Plane { axis, position: self.positions[axis.index()], keep_high: self.keep_high }
    }

    pub(super) fn plane(&self) -> Option<Plane>
    {
        self.preview.then(|| self.applied())
    }

    /// @brief 자르기 전의 안내선과 실제 절단선은 동시에 그리지 않는다.
    pub(super) fn guide(&self) -> Option<Plane>
    {
        (!self.preview).then(|| self.applied())
    }

    fn focus_input(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.inputs[self.visit.axis.index()].note.read(cx).focus.clone().focus(window, cx);
    }
}

impl Workspace
{
    /// @brief 보기를 닫아도 적용 위치와 미적용 입력을 현재 봉인 실행의 보기 안에만 보관한다.
    pub(in crate::orbit) fn toggle_cad_section(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(orbit) = &mut self.orbit else
        {
            return;
        };
        if let Some(panel) = &mut orbit.section
        {
            if !panel.ready(window, cx)
            {
                return;
            }
            orbit.stored_section = orbit.section.take();
            if let Some(targets) = &orbit.controls
            {
                targets.actions[3].handle().focus(window, cx);
            }
        }
        else
        {
            let panel = orbit.stored_section.take().unwrap_or_else(||
            {
                SectionView::new(orbit.envelope, window, cx)
            });
            panel.focus_input(window, cx);
            orbit.section = Some(panel);
        }
        orbit.refresh_section(cx);
    }
}

impl OrbitView
{
    /// @brief 같은 실행은 선택·시야까지 유지한다. 다른 실행은 메시를 캐시하지 않고 단면 초안만 분리한다.
    pub(crate) fn switch_run(&mut self, mut next: Self, cx: &Context<Workspace>)
        -> std::result::Result<(), &'static str>
    {
        if self.same_mesh(&next.mesh)
        {
            return Ok(());
        }
        if self.mesh.run_id == next.mesh.run_id
        {
            return Err("같은 CAD 실행의 원본이 달라졌습니다. 기존 형상을 유지합니다.");
        }
        if let Some(section) = self.section.as_ref().or(self.stored_section.as_ref())
            && section.inputs.iter().any(|input| input.note.read(cx).committed_value().is_none())
        {
            return Err("3D 단면에서 문자 조합을 먼저 마친 뒤 다른 CAD 실행을 여십시오.");
        }
        next.other_sections = std::mem::take(&mut self.other_sections);
        if let Some(section) = self.section.take().or_else(|| self.stored_section.take())
        {
            next.other_sections.insert((self.mesh.run_id, self.revision()), section);
        }
        next.stored_section = next.other_sections.remove(&(next.mesh.run_id, next.revision()));
        *self = next;
        Ok(())
    }

    /// @brief 실제로 잘려 사라진 몸체만 선택을 해제하고 남은 몸체는 유지한다.
    fn refresh_section(&mut self, cx: &mut Context<Workspace>)
    {
        if self.chosen.is_some_and(|index| !self.visible_indices().contains(&index))
        {
            self.select(None);
        }
        *self.frame.borrow_mut() = None;
        cx.notify();
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 기존 모서리에 딱 맞춘 경우 남는 면의 변만 표시하고 평면 내부 삼각형의 대각선은 그리지 않는다.
    #[test]
    fn coincident_edge_is_drawn_only_on_the_retained_face()
    {
        let cut = Plane { axis: Axis::X, position: 0., keep_high: true };
        let clip = |x|
        {
            let vertices = [[0., 0., 0.], [0., 1., 0.], [x, 0., 1.]];
            cut.clip(vertices, vertices.map(|[depth, x, y]| Vertex { x, y, depth }))
        };
        let edge = clip(1.).cut_line.unwrap();
        assert_eq!((edge[0].x - edge[1].x).abs(), 1.);
        assert!(clip(-1.).cut_line.is_none());
        assert!(clip(0.).cut_line.is_none());
    }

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

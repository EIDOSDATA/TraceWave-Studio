//! @brief 검증한 CAD 메시를 회전·확대하고 점 깊이로 앞쪽 몸체를 선택한다.

pub(crate) mod step;

use crate::board_scene::Drawing;
use crate::workspace::{Workspace, control, label, layer_control, section_title};
use gpui::{Bounds, ClickEvent, Context, Pixels, Point, Role, Window, canvas, div, point, prelude::*, px, rgb};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use tracewave_core::{CadMesh, Project, Result};
use uuid::Uuid;

mod camera;
mod controls;
mod focus;
mod layout;
mod navigation;
mod projection;
mod properties;
mod section;
mod visibility;
use visibility::Visibility;
use section::{Plane, SectionStroke, SectionView};

pub(crate) struct OrbitView
{
    mesh: Rc<CadMesh>,
    manifest: Option<std::path::PathBuf>,
    envelope: Envelope,
    camera: Camera,
    buttons: crate::pointer_buttons::Buttons,
    pan: Option<navigation::Pan>,
    layers: Vec<(Uuid, String)>,
    source_names: BTreeMap<Uuid, String>,
    show_ids: bool,
    hidden_layers: Rc<BTreeSet<Uuid>>,
    section: Option<SectionView>,
    stored_section: Option<SectionView>,
    other_sections: BTreeMap<(Uuid, Uuid), SectionView>,
    frame: Rc<RefCell<Option<Frame>>>,
    chosen: Option<usize>,
    fitted: bool,
    focused: bool,
    controls: Option<controls::Controls>,
    notice: Option<(String, bool)>,
    source_error: Option<String>,
}

impl OrbitView
{
    pub(crate) fn new(mesh: CadMesh, project: &Project) -> Result<Self>
    {
        let source = project.read_revision(mesh.revision_id)?;
        let layers = source_layers(&mesh, &source);
        let source_names = properties::source_names(project.design_scene(mesh.revision_id).ok().as_ref());
        let envelope = Envelope::from_mesh(&mesh);
        Ok(Self {
            mesh: Rc::new(mesh),
            manifest: None,
            envelope,
            camera: Camera::default(),
            buttons: Default::default(),
            pan: None,
            layers,
            source_names,
            show_ids: false,
            hidden_layers: Rc::default(),
            section: None,
            stored_section: None,
            other_sections: BTreeMap::new(),
            frame: Rc::default(),
            chosen: None,
            fitted: false,
            focused: false,
            controls: None,
            notice: None,
            source_error: None,
        })
    }

    /// @brief 직접 지정한 매니페스트는 작업 목록으로 바꾸지 않고 같은 경로에서 다시 읽는다.
    pub(crate) fn from_manifest(path: &std::path::Path, project: &Project) -> Result<Self>
    {
        let mut view = Self::new(project.read_cad_mesh(path)?, project)?;
        view.manifest = Some(path.to_owned());
        Ok(view)
    }

    pub(crate) fn revision(&self) -> Uuid
    {
        self.mesh.revision_id
    }

    /// @brief 화면 투영과 선택만 갱신하고 봉인한 메시나 계산 설정에는 기록하지 않는다.
    fn toggle_layer(&mut self, id: Uuid)
    {
        let hidden = Rc::make_mut(&mut self.hidden_layers);
        if !hidden.remove(&id)
        {
            hidden.insert(id);
            if self.chosen.is_some_and(|body| self.mesh.bodies[body].identity.layer_id == id)
            {
                self.select(None);
            }
        }
        *self.frame.borrow_mut() = None;
    }
}

impl Workspace
{
    /// @brief 현재 화면에 투영된 몸체만 봉인 메시의 순서대로 선택한다.
    fn step_cad_body(&mut self, backward: bool, cx: &mut Context<Self>)
    {
        if let Some(orbit) = &mut self.orbit
        {
            let visible = orbit.frame.borrow().as_ref().map_or_else(|| orbit.visible_indices(), |frame|
            {
                frame.visible_bodies.clone()
            });
            orbit.select(adjacent_body(&visible, orbit.chosen, backward));
            cx.notify();
        }
    }
}

fn adjacent_body(ordered: &[usize], selected: Option<usize>, backward: bool) -> Option<usize>
{
    let index = selected.and_then(|id| ordered.iter().position(|body| *body == id));
    match (index, backward)
    {
        (None, true) | (Some(0), true) => ordered.last().copied(),
        (Some(index), true) => ordered.get(index - 1).copied(),
        (None, false) => ordered.first().copied(),
        (Some(index), false) => ordered.get(index + 1).or_else(|| ordered.first()).copied(),
    }
}

/// @brief 메시가 만들어진 개정의 레이어 이름을 사용하고 표시할 몸체가 있는 항목을 추린다.
fn source_layers(mesh: &CadMesh, document: &Value) -> Vec<(Uuid, String)>
{
    let mut remaining: BTreeMap<_, _> = mesh.bodies.iter().map(|body| (body.identity.layer_id, body.identity.role.as_str())).collect();
    let mut layers = Vec::new();
    let stack = document["stackup"].as_array().into_iter().flatten();
    let surfaces = document["extensions"]["rfad.physical_setup"]["surfaces"].as_array().into_iter().flatten();
    for layer in stack.chain(surfaces)
    {
        let id = layer["id"].as_str().and_then(|id| Uuid::parse_str(id).ok());
        if let (Some(id), Some(title)) = (id, layer["name"].as_str().filter(|title| !title.is_empty()))
        {
            if remaining.remove(&id).is_some()
            {
                layers.push((id, title.to_owned()));
            }
        }
    }
    layers.extend(remaining.into_iter().map(|(id, role)| {
        let title = match role
        {
            "conductor" => "도체",
            "dielectric" => "유전체",
            "surface" => "표면 피복",
            _ => "CAD 레이어",
        };
        (id, format!("{title} · {id}"))
    }));
    layers
}

#[derive(Clone, Copy)]
struct Envelope
{
    center: [f64; 3],
    low: [f64; 3],
    high: [f64; 3],
    diameter: f64,
}

impl Envelope
{
    fn from_mesh(mesh: &CadMesh) -> Self
    {
        Self::from_vertices(mesh.bodies.iter().flat_map(|body| &body.vertices))
    }

    /// @brief 전체 또는 한 몸체의 실제 정점에서 동일한 좌표 경계를 계산한다.
    fn from_vertices<'a>(vertices: impl Iterator<Item = &'a [f64; 3]>) -> Self
    {
        let (lo, hi) = vertices
            .fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |(mut lo, mut hi), vertex| {
                for i in 0..3
                {
                    lo[i] = lo[i].min(vertex[i]);
                    hi[i] = hi[i].max(vertex[i]);
                }
                (lo, hi)
            });
        let center = std::array::from_fn(|i| (hi[i] + lo[i]) * 0.5);
        let diameter = (hi[0] - lo[0]).hypot(hi[1] - lo[1]).hypot(hi[2] - lo[2]).max(1e-6);
        Self { center, low: lo, high: hi, diameter }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Camera
{
    azimuth: f64,
    elevation: f64,
    zoom: f64,
    /// @brief 시야 중심에서 회전한 경계 중심까지의 가로·세로 거리다. 단위는 메시와 같다.
    offset: [f64; 2],
}

#[derive(Clone, Copy)]
struct Vertex
{
    x: f64,
    y: f64,
    depth: f64,
}

struct Triangle
{
    vertices: [Vertex; 3],
    body: usize,
}

struct Frame
{
    bounds: Bounds<Pixels>,
    camera: Camera,
    surface: Visibility,
    cut_lines: Vec<[Vertex; 2]>,
    visible_bodies: Vec<usize>,
}

fn project(mesh: &CadMesh, bounds: Bounds<Pixels>, envelope: Envelope, camera: Camera,
    hidden: &BTreeSet<Uuid>, section: Option<Plane>, scale: f32) -> Frame
{
    let project_vertex = camera.projector(bounds, envelope);
    let mut triangles = Vec::new();
    let mut cut_lines = Vec::new();
    let mut visible_bodies = Vec::new();
    for (index, body) in mesh.bodies.iter().enumerate().filter(|(_, body)| !hidden.contains(&body.identity.layer_id))
    {
        let first_triangle = triangles.len();
        let vertices: Vec<_> = body.vertices.iter().map(project_vertex).collect();
        for face in &body.triangles
        {
            let visible = face.map(|i| vertices[i]);
            if let Some(plane) = section
            {
                let polygon = plane.clip(face.map(|i| body.vertices[i]), visible);
                for end in 2..polygon.size
                {
                    triangles.push(triangle(index, [polygon.points[0], polygon.points[end - 1], polygon.points[end]]));
                }
                cut_lines.extend(polygon.cut_line);
            }
            else
            {
                triangles.push(triangle(index, visible));
            }
        }
        if triangles.len() > first_triangle
        {
            visible_bodies.push(index);
        }
    }
    let surface = Visibility::new(bounds, scale, triangles);
    Frame { bounds, camera, surface, cut_lines, visible_bodies }
}

fn triangle(body: usize, vertices: [Vertex; 3]) -> Triangle
{
    Triangle { body, vertices }
}

fn paint(window: &mut Window, mesh: &CadMesh, frame: &Frame, selected: Option<usize>)
{
    frame.surface.paint(|bounds, body|
    {
        let color = match (selected == Some(body), mesh.bodies[body].identity.role.as_str())
        {
            (true, _) => 0x134ba5,
            (_, "conductor") => 0xb87c3f,
            (_, "dielectric") => 0x6d9396,
            (_, "surface") => 0x647681,
            _ => 0x454f63,
        };
        window.paint_quad(gpui::fill(bounds, rgb(color)));
    });
    if !frame.cut_lines.is_empty()
    {
        let mut line = SectionStroke::new(1.4);
        for segment in &frame.cut_lines
        {
            let [start, end] = segment.map(|vertex| point(px(vertex.x as f32), px(vertex.y as f32)));
            line.segment(start, end);
        }
        line.paint(window, 0x145695);
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    #[test]
    fn body_navigation_wraps_in_mesh_order_and_skips_hidden_indices()
    {
        let visible = [0, 3, 8];
        assert_eq!(adjacent_body(&visible, None, false), Some(0));
        assert_eq!(adjacent_body(&visible, Some(3), false), Some(8));
        assert_eq!(adjacent_body(&visible, Some(8), false), Some(0));
        assert_eq!(adjacent_body(&visible, Some(0), true), Some(8));
        assert_eq!(adjacent_body(&visible, Some(8), true), Some(3));
        assert_eq!(adjacent_body(&visible, Some(2), true), Some(8));
        assert_eq!(adjacent_body(&[], Some(2), false), None);
    }

    /// @brief 두 면의 평균 깊이와 관계없이 포인터 위치에 따라 보이는 몸체와 선택이 함께 바뀐다.
    #[test]
    fn overlapping_faces_use_cursor_depth()
    {
        let triangle = |body, [a, b, c]: [f64; 3]| Triangle
        {
            vertices: [
                Vertex { x: 0.0, y: 0.0, depth: a },
                Vertex { x: 10.0, y: 0.0, depth: b },
                Vertex { x: 0.0, y: 10.0, depth: c },
            ],
            body,
        };
        let bounds = Bounds::new(point(px(0.), px(0.)), gpui::size(px(10.), px(10.)));
        for scale in [1., 1.5, 2.]
        {
            let faces = vec![triangle(2, [3., 0., 0.]), triangle(6, [1.5; 3])];
            let surface = Visibility::new(bounds, scale, faces);
            assert_eq!(surface.hit(point(px(1.), px(1.))), Some(2));
            assert_eq!(surface.hit(point(px(7.), px(1.))), Some(6));
            assert_eq!(surface.hit(point(px(8.), px(8.))), None);
            surface.paint(|rect, body|
            {
                assert_eq!(surface.hit(rect.center()), Some(body));
            });
        }
    }

    /// @brief 화면 밖으로 확대된 정점과 수평 변을 잘라내고 깊이가 같을 때 먼저 등록한 몸체를 보인다.
    #[test]
    fn clipped_faces_share_the_pixel_grid_and_break_ties_in_mesh_order()
    {
        let bounds = Bounds::new(point(px(-1.), px(15.)), gpui::size(px(5.), px(5.)));
        let vertices = [
            Vertex { x: -50., y: 15., depth: 2. },
            Vertex { x: 50., y: 15., depth: 2. },
            Vertex { x: 0., y: 50., depth: 2. },
        ];
        let faces = vec![triangle(9, vertices), triangle(3, vertices)];
        let surface = Visibility::new(bounds, 2., faces);
        assert_eq!(surface.hit(point(px(-1.), px(15.))), Some(3));
        assert_eq!(surface.hit(point(px(3.9), px(19.9))), Some(3));
        assert_eq!(surface.hit(point(px(4.), px(16.))), None);
        assert_eq!(surface.hit(point(px(2.), px(14.9))), None);
        assert_eq!(surface.hit(point(px(2.), px(20.))), None);
    }
}

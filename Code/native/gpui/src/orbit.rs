//! @brief 검증한 CAD 메시를 회전·확대하고 점 깊이로 앞쪽 몸체를 선택한다.

pub(crate) mod step;

use crate::board_scene::Drawing;
use crate::workspace::{Workspace, control, label, layer_control, section_title};
use gpui::{Bounds, ClickEvent, Context, PathBuilder, Pixels, Point, Role, Window, canvas, div, point, prelude::*, px, rgb};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use tracewave_core::{CadMesh, Project, Result};
use uuid::Uuid;

mod section;
use section::{Plane, SectionView};

pub(crate) struct OrbitView
{
    mesh: Rc<CadMesh>,
    envelope: Envelope,
    camera: Camera,
    layers: Vec<(Uuid, String)>,
    hidden_layers: Rc<BTreeSet<Uuid>>,
    section: Option<SectionView>,
    frame: Rc<RefCell<Option<Frame>>>,
    chosen: Option<usize>,
}

impl OrbitView
{
    pub(crate) fn new(mesh: CadMesh, project: &Project) -> Result<Self>
    {
        let source = project.read_revision(mesh.revision_id)?;
        let layers = source_layers(&mesh, &source);
        let envelope = Envelope::from_mesh(&mesh);
        Ok(Self {
            mesh: Rc::new(mesh),
            envelope,
            camera: Camera { azimuth: 0.0, elevation: 0.42, zoom: 1.0 },
            layers,
            hidden_layers: Rc::default(),
            section: None,
            frame: Rc::default(),
            chosen: None,
        })
    }

    pub(crate) fn revision(&self) -> Uuid
    {
        self.mesh.revision_id
    }

    pub(crate) fn render(&self, saved: Uuid, drawing: &Drawing, cx: &mut Context<Workspace>) -> impl IntoElement
    {
        let create = self.frame.clone();
        let draw = self.frame.clone();
        let layout_mesh = self.mesh.clone();
        let paint_mesh = self.mesh.clone();
        let hidden = self.hidden_layers.clone();
        let section = self.section.as_ref().and_then(SectionView::plane);
        let visible_bodies = self.mesh.bodies.iter().filter(|body|
            !hidden.contains(&body.identity.layer_id)
                && section.is_none_or(|plane| body.vertices.iter().any(|vertex| plane.contains(vertex)))).count();
        let camera = self.camera;
        let envelope = self.envelope;
        let section_controls = self.section.as_ref().map(|section| section.render(envelope, cx));
        let chosen = self.chosen;
        let click = cx.listener(|workspace, event: &ClickEvent, _, cx| {
            if let (Some(orbit), ClickEvent::Mouse(event)) = (&mut workspace.orbit, event)
            {
                orbit.chosen = orbit.frame.borrow().as_ref().and_then(|frame| hit(frame, event.up.position));
                cx.notify();
            }
        });
        let move_camera = |angle: f64, lift: f64, zoom: f64| cx.listener(move |workspace: &mut Workspace, _: &ClickEvent, _, cx| {
            if let Some(orbit) = &mut workspace.orbit
            {
                orbit.camera.azimuth = (orbit.camera.azimuth + angle) % std::f64::consts::TAU;
                orbit.camera.elevation = (orbit.camera.elevation + lift).clamp(-1.5_f64, 1.5_f64);
                orbit.camera.zoom = (orbit.camera.zoom * zoom).clamp(0.25_f64, 16.0_f64);
                cx.notify();
            }
        });
        let caption = if saved == self.mesh.revision_id
        {
            format!("저장 개정의 CAD · {}", self.mesh.revision_id)
        }
        else
        {
            format!("이전 개정의 CAD · {}", self.mesh.revision_id)
        };
        let target = chosen.and_then(|index| {
            let mut sources = self.mesh.bodies[index].identity.source_entity_ids.iter().copied().filter(|id| drawing.has_entity(*id));
            let source = sources.next()?;
            sources.next().is_none().then_some(source)
        });
        let selection = self.chosen.map_or_else(|| "선택한 몸체 없음".to_owned(), |index| {
            let identity = &self.mesh.bodies[index].identity;
            let sources = identity.source_entity_ids.iter().map(Uuid::to_string).collect::<Vec<_>>();
            format!("몸체 {} · 원본 {} · 레이어 {}", identity.id, sources.join(", "), identity.layer_id)
        });
        div().w_full().flex().flex_col().gap_2().child(section_title("CAD 표시 메시"))
            .child(label("cad-revision", caption))
            .child(label("cad-run", format!("CAD 실행 {}", self.mesh.run_id)))
            .child(div().flex().child(control("cad-section-toggle", "단면", 15)
                .aria_selected(self.section.is_some()).when(self.section.is_some(), |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(|workspace, _, _, cx| {
                    if let Some(orbit) = &mut workspace.orbit
                    {
                        orbit.section = if orbit.section.is_some() { None } else { Some(SectionView::new(orbit.envelope, cx)) };
                        orbit.refresh_section(cx);
                    }
                }))))
            .when_some(section_controls, |panel, controls| panel.child(controls))
            .child(div().id("cad-layer-list").accessibility_id("cad-layer-list").role(Role::Group)
                .aria_label("3D 레이어 표시").flex().flex_wrap().gap_2()
                .children(self.layers.iter().enumerate().map(|(index, (id, title))| {
                    let id = *id;
                    layer_control(format!("cad-layer-{id}").into(), title, !self.hidden_layers.contains(&id), 24 + index as isize)
                        .on_click(cx.listener(move |workspace: &mut Workspace, _, _, cx| {
                            if let Some(orbit) = &mut workspace.orbit
                            {
                                orbit.toggle_layer(id);
                                cx.notify();
                            }
                        }))
                })))
            .child(div().id("cad-view").accessibility_id("cad-view").role(Role::Image)
                .aria_label(format!("CAD 표시 메시 · 몸체 {}개 중 {visible_bodies}개 표시", self.mesh.bodies.len()))
                .w_full().h(px(300.)).overflow_hidden()
                .border_1().border_color(rgb(0xd0d8e3)).bg(rgb(0xe9f0f6))
                .on_click(click)
                .child(canvas(move |bounds, _, _| {
                    let mut frame = create.borrow_mut();
                    if !frame.as_ref().is_some_and(|frame| frame.bounds == bounds && frame.camera == camera)
                    {
                        *frame = Some(project(&layout_mesh, bounds, envelope, camera, &hidden, section));
                    }
                }, move |_, _, window, _| {
                    if let Some(frame) = draw.borrow().as_ref()
                    {
                        paint(window, &paint_mesh, frame, chosen);
                    }
                }).size_full()))
            .child(div().flex().gap_2()
                .child(control("cad-left", "왼쪽 회전", 9).on_click(move_camera(-0.3, 0., 1.)))
                .child(control("cad-right", "오른쪽 회전", 10).on_click(move_camera(0.3, 0., 1.)))
                .child(control("cad-tilt", "위로 회전", 11).on_click(move_camera(0., 0.18, 1.)))
                .child(control("cad-enlarge", "CAD 확대", 12).on_click(move_camera(0., 0., 1.25)))
                .child(control("cad-reduce", "CAD 축소", 13).on_click(move_camera(0., 0., 0.8))))
            .child(div().id("cad-picked").accessibility_id("cad-picked").role(Role::Status).aria_label(selection.clone()).child(selection))
            .child(div().id("cad-body-navigation").role(Role::Group).aria_label("보이는 3D 몸체 선택").flex().flex_wrap().gap_2()
                .when(visible_bodies != 0, |actions| actions
                    .child(control("cad-body-previous", "이전 몸체 선택", 76)
                        .on_click(cx.listener(|workspace, _, _, cx| workspace.step_cad_body(true, cx))))
                    .child(control("cad-body-next", "다음 몸체 선택", 77)
                        .on_click(cx.listener(|workspace, _, _, cx| workspace.step_cad_body(false, cx)))))
                .when_some(target, |actions, source| actions.child(control("cad-show-source", "2D 설계에서 원본 찾기", 78)
                    .on_click(cx.listener(move |workspace, _, window, cx| workspace.locate_cad_source(source, window, cx))))))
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
                self.chosen = None;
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
            orbit.chosen = orbit.frame.borrow().as_ref()
                .and_then(|frame| adjacent_body(&frame.visible_bodies, orbit.chosen, backward));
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
        let (lo, hi) = mesh.bodies.iter().flat_map(|body| &body.vertices)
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
    depth: f64,
}

struct Frame
{
    bounds: Bounds<Pixels>,
    camera: Camera,
    triangles: Vec<Triangle>,
    cut_lines: Vec<[Vertex; 2]>,
    visible_bodies: Vec<usize>,
}

fn project(mesh: &CadMesh, bounds: Bounds<Pixels>, envelope: Envelope, camera: Camera,
    hidden: &BTreeSet<Uuid>, section: Option<Plane>) -> Frame
{
    let (sin, cos) = camera.azimuth.sin_cos();
    let (lift, inclination) = camera.elevation.sin_cos();
    let scale = f64::from(bounds.size.width.min(bounds.size.height)) * 0.86 * camera.zoom / envelope.diameter;
    let anchor = bounds.center();
    let project_vertex = |vertex: &[f64; 3]| {
        let [x, y, z] = std::array::from_fn(|i| vertex[i] - envelope.center[i]);
        let horizontal = cos * x - sin * y;
        let longitudinal = sin * x + cos * y;
        Vertex {
            x: f64::from(anchor.x) + horizontal * scale,
            y: f64::from(anchor.y) + (lift * longitudinal - inclination * z) * scale,
            depth: longitudinal * inclination + z * lift,
        }
    };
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
    triangles.sort_by(|a, b| a.depth.total_cmp(&b.depth));
    Frame { bounds, camera, triangles, cut_lines, visible_bodies }
}

fn triangle(body: usize, vertices: [Vertex; 3]) -> Triangle
{
    Triangle { body, vertices, depth: vertices.iter().map(|vertex| vertex.depth).sum::<f64>() / 3.0 }
}

fn paint(window: &mut Window, mesh: &CadMesh, frame: &Frame, selected: Option<usize>)
{
    for triangle in &frame.triangles
    {
        let [a, b, c] = triangle.vertices.map(|v| point(px(v.x as f32), px(v.y as f32)));
        let color = match (selected == Some(triangle.body), mesh.bodies[triangle.body].identity.role.as_str())
        {
            (true, _) => 0x134ba5,
            (_, "conductor") => 0xb87c3f,
            (_, "dielectric") => 0x6d9396,
            (_, "surface") => 0x647681,
            _ => 0x454f63,
        };
        let mut path = PathBuilder::fill();
        path.move_to(a);
        path.line_to(b);
        path.line_to(c);
        path.close();
        if let Ok(path) = path.build()
        {
            window.paint_path(path, rgb(color));
        }
    }
    if !frame.cut_lines.is_empty()
    {
        let mut line = PathBuilder::stroke(px(1.4));
        for segment in &frame.cut_lines
        {
            let [start, end] = segment.map(|vertex| point(px(vertex.x as f32), px(vertex.y as f32)));
            line.move_to(start);
            line.line_to(end);
        }
        if let Ok(path) = line.build()
        {
            window.paint_path(path, rgb(0x145695));
        }
    }
}

fn hit(frame: &Frame, position: Point<Pixels>) -> Option<usize>
{
    let x = f64::from(position.x);
    let y = f64::from(position.y);
    frame.triangles.iter().rev()
        .filter_map(|triangle| depth_at(triangle, x, y).map(|depth| (depth, triangle.body)))
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, body)| body)
}

fn depth_at(triangle: &Triangle, x: f64, y: f64) -> Option<f64>
{
    let [a, b, c] = triangle.vertices;
    let denominator = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
    if denominator.abs() < 1e-9
    {
        return None;
    }
    let u = ((b.y - c.y) * (x - c.x) + (c.x - b.x) * (y - c.y)) / denominator;
    let v = ((c.y - a.y) * (x - c.x) + (a.x - c.x) * (y - c.y)) / denominator;
    let w = 1.0 - u - v;
    if u.min(v).min(w) < -1e-9
    {
        return None;
    }
    Some(u * a.depth + v * b.depth + w * c.depth)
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

    #[test]
    fn overlapping_faces_use_cursor_depth()
    {
        let triangle = |body, [a, b, c]: [f64; 3], depth| Triangle {
            vertices: [
                Vertex { x: 0.0, y: 0.0, depth: a },
                Vertex { x: 10.0, y: 0.0, depth: b },
                Vertex { x: 0.0, y: 10.0, depth: c },
            ],
            depth,
            body,
        };
        let frame = Frame {
            bounds: Bounds::default(),
            camera: Camera { azimuth: 0.0, elevation: 0.0, zoom: 1.0 },
            triangles: vec![triangle(2, [3.0, 0.0, 0.0], 1.0), triangle(6, [1.5, 1.5, 1.5], 1.5)],
            cut_lines: Vec::new(),
            visible_bodies: vec![2, 6],
        };
        assert_eq!(hit(&frame, point(px(1.), px(1.))), Some(2));
        assert_eq!(hit(&frame, point(px(8.), px(1.))), Some(6));
        assert_eq!(hit(&frame, point(px(8.), px(8.))), None);
    }
}

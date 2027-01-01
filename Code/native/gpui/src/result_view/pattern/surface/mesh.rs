//! @brief 코어의 실제 구면 좌표와 이음 규칙으로 정투영한 망을 그리며 같은 좌표에서 표본을 선택한다.

use super::camera::{Camera, Projection};
use crate::result_view::pattern::chart::paint_tick;
use crate::workspace::stroke;
use gpui::{App, Bounds, PathBuilder, Pixels, Point, Rgba, Window, fill, point, px, rgb, size};
use tracewave_core::{RadiationPattern, RadiationSurfacePoint};

pub(super) const COLORS: usize = 12;

/// @brief 화면에 올리는 한 기록점의 좌표와 표시 반경을 묶는다.
#[derive(Clone, Copy)]
struct Vertex
{
    position: [f64; 3],
    radius: f64,
}

/// @brief 그림과 표식, 포인터 조회에서 같은 원본 격자와 투영을 사용한다.
pub(super) struct Mesh
{
    vertices: Vec<Option<Vertex>>,
    projection: Projection,
    columns: usize,
    selected: usize,
    pub(super) record: RadiationSurfacePoint,
}

impl Mesh
{
    /// @brief 없는 표본에 영점을 만들지 않고 행 우선 순번을 그대로 유지한다.
    pub(super) fn new(pattern: &RadiationPattern, marker: [usize; 2], floor: Option<f64>, camera: Camera) -> Option<Self>
    {
        let [theta, phi] = marker;
        let record = pattern.surface_point(theta, phi, floor)?;
        let projection = camera.projection(record.xyz);
        let columns = pattern.phi_deg.len();
        let selected = theta * columns + phi;
        let mut vertices = Vec::with_capacity(pattern.theta_deg.len() * columns);
        for row in 0..pattern.theta_deg.len()
        {
            for column in 0..columns
            {
                vertices.push(pattern.surface_point(row, column, floor).map(|sample| Vertex
                {
                    position: projection.project(sample.xyz),
                    radius: sample.radius,
                }));
            }
        }
        Some(Self { vertices, projection, columns, selected, record })
    }

    /// @brief 화면에서 가까운 기록점만 고르고 같은 위치에 여러 방향이 겹치면 앞쪽을 우선한다.
    pub(super) fn pick(&self, bounds: Bounds<Pixels>, cursor: Point<Pixels>) -> Option<[usize; 2]>
    {
        if !bounds.contains(&cursor)
        {
            return None;
        }
        let choices = self.vertices.iter().enumerate().filter_map(|(index, vertex)|
        {
            let vertex = vertex.as_ref()?;
            let position = screen(bounds, vertex.position);
            if vertex.radius == 0. || !bounds.contains(&position)
            {
                return None;
            }
            let delta = position - cursor;
            let distance = f64::from(delta.x).hypot(f64::from(delta.y));
            Some((index, distance, vertex.position[2]))
        });
        let index = nearest(choices)?;
        Some([index / self.columns, index % self.columns])
    }

    /// @brief 표본이 실제로 존재하는 선분만 그리고 원래의 선분 반경으로 색을 정한다.
    pub(super) fn paint(&self, window: &mut Window, cx: &mut App, bounds: Bounds<Pixels>, pattern: &RadiationPattern)
    {
        let mut groups: [PathBuilder; COLORS] = std::array::from_fn(|_| PathBuilder::stroke(px(1.)));
        for [from, to] in pattern.surface_edges()
        {
            if let (Some(start), Some(end)) = (self.vertices[from], self.vertices[to])
            {
                let a = screen(bounds, start.position);
                let b = screen(bounds, end.position);
                if a != b
                {
                    let group = color_index((start.radius + end.radius) * 0.5);
                    groups[group].move_to(a);
                    groups[group].line_to(b);
                }
            }
        }
        for (index, builder) in groups.into_iter().enumerate()
        {
            if let Ok(path) = builder.build()
            {
                window.paint_path(path, color(index));
            }
        }
        self.paint_axes(window, cx, bounds);
        if let Some(marker) = self.vertices[self.selected]
        {
            let selected = screen(bounds, marker.position);
            window.paint_quad(fill(Bounds::new(selected - point(px(5.), px(5.)), size(px(10.), px(10.))), rgb(0xffffff)));
            window.paint_quad(fill(Bounds::new(selected - point(px(3.), px(3.)), size(px(6.), px(6.))), rgb(0x1c2533)));
        }
    }

    /// @brief 확대하거나 회전해도 좌표축 문자가 차트 밖으로 벗어나지 않도록 모서리에 고정한다.
    fn paint_axes(&self, window: &mut Window, cx: &mut App, bounds: Bounds<Pixels>)
    {
        let (inset, length, label_offset) = axis_layout(bounds);
        let origin = point(bounds.left() + px(inset), bounds.bottom() - px(inset));
        for (axis, tint, label) in [([1., 0., 0.], 0xab3026, "X"), ([0., 1., 0.], 0x197c45, "Y"), ([0., 0., 1.], 0x165cca, "Z")]
        {
            let [x, y, _] = self.projection.direction(axis);
            let delta = point(px(x as f32), px(y as f32));
            let line = [origin, origin + delta * length];
            let center = origin + delta * label_offset;
            // 확대 시 망과 교차한 좌표 선과 글자가 같은 색으로 섞이지 않게 가장자리를 밝힌다.
            stroke(window, line.into_iter(), px(4.), rgb(0xf8fafc).into());
            stroke(window, line.into_iter(), px(2.), rgb(tint).into());
            window.paint_quad(fill(Bounds::new(center - point(px(5.), px(6.)), size(px(10.), px(12.))), rgb(0xf8fafc)));
            paint_tick(window, cx, center, label.to_owned());
        }
    }
}

/// @brief 작은 그림에서는 좌표축만 줄이고 시점, 글자 크기와 표본 선택 좌표를 유지한다.
pub(super) fn axis_layout(bounds: Bounds<Pixels>) -> (f32, f32, f32)
{
    if bounds.size.width.min(bounds.size.height) < px(320.)
    {
        (30., 15., 23.)
    }
    else
    {
        (46., 27., 36.)
    }
}

/// @brief 화면의 짧은 변을 기준으로 축 비율을 유지한다.
fn screen(bounds: Bounds<Pixels>, [x, y, _]: [f64; 3]) -> Point<Pixels>
{
    let scale = (bounds.size.width.min(bounds.size.height) * 0.5 - px(18.)).max(px(1.));
    bounds.center() + point(scale * x as f32, scale * y as f32)
}

/// @brief 선택 반경 10픽셀 밖의 빈 공간을 누르면 현재 방향을 유지한다.
pub(super) fn nearest(candidates: impl Iterator<Item = (usize, f64, f64)>) -> Option<usize>
{
    candidates.filter(|(_, distance, _)| *distance <= 10.)
        .min_by(|(_, a, front), (_, b, back)| a.total_cmp(b).then_with(|| back.total_cmp(front)))
        .map(|(index, _, _)| index)
}

/// @brief 색 인덱스는 확대율과 무관한 표시 반경으로 정한다.
pub(super) fn color_index(radius: f64) -> usize
{
    (radius.clamp(0., 1.) * (COLORS - 1) as f64).round() as usize
}

/// @brief 격자와 색 범례에 같은 저진폭·고진폭 색을 사용한다.
pub(super) fn color(index: usize) -> Rgba
{
    let blend = index as u32;
    let steps = (COLORS - 1) as u32;
    let channel = |first, last| (first * (steps - blend) + last * blend) / steps;
    rgb(channel(40, 227) << 16 | channel(135, 101) << 8 | channel(158, 31))
}

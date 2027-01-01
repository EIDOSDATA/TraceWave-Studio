//! @brief 계산에 쓰이는 XY 형상과 비균일 격자선, 국부 특징 및 자원 추정치를 그린다.

use super::{label, output_review, rows, section_title, shown, table_with_spans, text};
use crate::{board_scene::Projection, workspace::stroke};
use gpui::{Bounds, Div, PathBuilder, Pixels, Role, Window, canvas, div, fill, point, prelude::*, px, rgb, size};
use serde_json::Value;

mod properties;
pub(super) use properties::features;

struct MeshDrawing
{
    lines: [Vec<f64>; 2],
    lower: [f64; 2],
    upper: [f64; 2],
    solids: Vec<Solid>,
    ports: Vec<[[f64; 2]; 2]>,
}

struct Solid
{
    vertices: Vec<[f64; 2]>,
    height_mm: f64,
    dielectric: bool,
}

impl MeshDrawing
{
    fn read(report: &Value) -> Option<Self>
    {
        let coordinates = &report["mesh"]["lines_mm"];
        let read_lines = |key: &str| rows(&coordinates[key]).iter().filter_map(Value::as_f64).collect::<Vec<_>>();
        let lines = [read_lines("x"), read_lines("y")];
        let lower = [*lines[0].first()?, *lines[1].first()?];
        let upper = [*lines[0].last()?, *lines[1].last()?];
        if lower[0] >= upper[0] || lower[1] >= upper[1]
        {
            return None;
        }
        let mut solids = Vec::new();
        let mut ports = Vec::new();
        for entry in rows(&report["model"]["included"])
        {
            let dielectric = entry["role"] == "dielectric";
            for primitive in rows(&entry["primitives"])
            {
                match primitive["kind"].as_str()
                {
                    Some("segment") =>
                    {
                        if let Some(endpoints) = point_xy(&primitive["start_mm"]).zip(point_xy(&primitive["stop_mm"]))
                        {
                            ports.push([endpoints.0, endpoints.1]);
                        }
                    }
                    Some("box") =>
                    {
                        let bounds = &primitive["bounds_mm"];
                        if let Some(([x0, x1, y0, y1], height_mm)) = rectangle(bounds).zip(bounds[2][0].as_f64())
                        {
                            solids.push(Solid { vertices:vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], height_mm, dielectric });
                        }
                    }
                    Some("polygon") =>
                    {
                        let vertices: Vec<_> = rows(&primitive["points_mm"]).iter().filter_map(point_xy).collect();
                        if let Some(height_mm) = primitive["z_mm"][0].as_f64().filter(|_| vertices.len() >= 3)
                        {
                            solids.push(Solid { vertices, height_mm, dielectric });
                        }
                    }
                    _ => (),
                }
            }
        }
        solids.sort_by(|a, b| b.dielectric.cmp(&a.dielectric).then_with(|| a.height_mm.total_cmp(&b.height_mm)));
        Some(Self { lines, lower, upper, solids, ports })
    }

    fn paint(&self, window: &mut Window, bounds: Bounds<Pixels>)
    {
        let projection = Projection::fit(bounds, [self.lower, self.upper], 1.0);
        let lower = projection.apply(self.lower);
        let upper = projection.apply(self.upper);
        let mesh_bounds = Bounds::new(point(lower.x, upper.y), size(upper.x - lower.x, lower.y - upper.y));
        window.paint_quad(fill(mesh_bounds, rgb(0xf2f6fb)));
        let top_copper = self.solids.last().filter(|solid| !solid.dielectric).map(|solid| solid.height_mm);
        for solid in &self.solids
        {
            let color = if solid.dielectric
            {
                rgb(0xc6e1cf)
            }
            else if Some(solid.height_mm) == top_copper
            {
                rgb(0xe4892e)
            }
            else
            {
                rgb(0xe8a24d).opacity(0.4)
            };
            if let Some((start, remaining)) = solid.vertices.split_first()
            {
                let mut path = PathBuilder::fill();
                path.move_to(projection.apply(*start));
                for vertex in remaining
                {
                    path.line_to(projection.apply(*vertex));
                }
                path.close();
                if let Ok(path) = path.build()
                {
                    window.paint_path(path, color);
                }
            }
        }
        let mut grid = PathBuilder::stroke(px(0.65));
        let mut previous = None::<Pixels>;
        for &value in &self.lines[0]
        {
            let x = projection.apply([value, self.lower[1]]).x;
            if previous.is_none_or(|prior| x - prior >= px(0.85))
            {
                grid.move_to(point(x, mesh_bounds.top()));
                grid.line_to(point(x, mesh_bounds.bottom()));
                previous = Some(x);
            }
        }
        previous = None;
        for &value in &self.lines[1]
        {
            let y = projection.apply([self.lower[0], value]).y;
            if previous.is_none_or(|prior| prior - y >= px(0.85))
            {
                grid.move_to(point(mesh_bounds.left(), y));
                grid.line_to(point(mesh_bounds.right(), y));
                previous = Some(y);
            }
        }
        if let Ok(path) = grid.build()
        {
            window.paint_path(path, rgb(0x7793b5).opacity(0.6));
        }
        for [start, stop] in &self.ports
        {
            let start = projection.apply(*start);
            let stop = projection.apply(*stop);
            let color = rgb(0x993a26);
            stroke(window, [start, stop].into_iter(), px(2.), color.into());
            window.paint_quad(fill(Bounds::new(point(start.x - px(2.5), start.y - px(2.5)), size(px(5.), px(5.))), color));
        }
    }
}

fn point_xy(value: &Value) -> Option<[f64; 2]>
{
    Some([value[0].as_f64()?, value[1].as_f64()?])
}

fn rectangle(value: &Value) -> Option<[f64; 4]>
{
    Some([value[0][0].as_f64()?, value[0][1].as_f64()?, value[1][0].as_f64()?, value[1][1].as_f64()?])
}

/// @brief 계산 영역을 줄여야 하는 작은 창에서는 국부 특징을 그림 아래로 내린다.
pub(super) fn plot(report: &Value, window: &Window, gap: impl FnMut(usize, usize, &str, String) -> Div) -> Div
{
    let Some(drawing) = MeshDrawing::read(report) else
    {
        return div().child(label("solver-review-xy-empty", "표시할 계산 격자선이 없습니다.".to_owned()));
    };
    let caption = format!("XY 계산 격자 · X {}선 · Y {}선 · 급전 {}개",
        drawing.lines[0].len(), drawing.lines[1].len(), drawing.ports.len());
    // 짧은 창에서도 제목과 범례가 들어갈 공간을 남기고 XY 평면의 종횡비는 투영에서 보존한다.
    let height = (window.viewport_size().height * 0.5 - window.rem_size() * 3.5).clamp(px(220.), px(320.));
    let plot = div().min_w_0().flex_basis(px(394.)).flex_grow(3.).flex().flex_col().gap_1()
        .child(label("solver-review-xy-count", caption.clone()))
        .child(div().id("solver-review-xy").accessibility_id("solver-review-xy").role(Role::Image)
            .aria_label(caption).h(height).w_full().bg(rgb(0xffffff)).border_1().border_color(rgb(0xd0d8e3))
            .child(canvas(|_, _, _| (), move |bounds, _, window, _| drawing.paint(window, bounds)).size_full()))
        .child(label("solver-review-xy-legend", "초록 유전체 · 주황 도체 · 적갈색 급전 · 파랑 계산 격자선".to_owned()));
    div().flex().flex_wrap().gap_3().child(plot)
        .child(properties::local_features(report, gap).min_w_0().flex_basis(px(210.)).flex_grow(1.))
}

/// @brief 각 축의 인접 선 사이 구간만 세고 축 하나라도 불완전하면 셀 수를 미정으로 둔다.
fn cell_count(mesh: &Value) -> String
{
    let count = ["x", "y", "z"].into_iter().try_fold(1usize, |total, axis|
    {
        let lines = rows(&mesh["lines_mm"][axis]);
        if lines.len() < 2
        {
            return None;
        }
        total.checked_mul(lines.len() - 1)
    });
    count.map_or_else(|| "미정".to_owned(), |value| format!("{value}개"))
}

/// @brief 현재 입력의 예상치와 실제 해석에서 기록한 자원 사용량을 구분한다.
fn resource_basis(report: &Value) -> &'static str
{
    if report["estimated"]["kind"] == "initial_estimate_not_measured"
    {
        "현재 입력 기준 · 실행 전 추정"
    }
    else
    {
        "자원 추정 근거 미정"
    }
}

pub(super) fn resources(report: &Value) -> Div
{
    let mesh = &report["mesh"];
    let headers = ["계산 격자점", "셀", "자원 사용량"];
    let values = [
        shown(&report["estimated"]["estimated_grid_points"], "개"),
        cell_count(mesh),
        resource_basis(report).to_owned(),
    ];
    let data = headers.into_iter().zip(values).enumerate().map(|(index, (title, value))|
        (format!("solver-review-mesh-resource-{index}"), vec![title.to_owned(), value])).collect();
    div().flex().flex_col().gap_2()
        .child(table_with_spans("solver-review-mesh-resources", "계산 격자와 자원 추정", &["항목", "계산 값"], &[2, 3], data))
        .child(output_review::budget(report))
        .child(label("solver-review-mesh-sha", format!("계산 격자 SHA-256 {}", text(&mesh["lines_sha256"]))))
}

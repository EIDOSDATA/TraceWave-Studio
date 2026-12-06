//! @brief 봉인한 복소 E/H를 성분별 Yee 좌표의 단면과 직접 표본으로 표시한다.

use gpui::{
    Bounds, ClickEvent, Context, Div, FocusHandle, Pixels, Point, Role, ScrollAnchor, ScrollHandle,
    Stateful, Subscription, Window, canvas, div, fill, point, prelude::*, px, rgb, size,
};
use serde_json::{Value, json};
use std::cell::Cell;
use std::rc::Rc;
use tracewave_core::{FieldQuery, Project};

use super::{action, array, source_button, status};
use crate::workspace::{Workspace, control, scroll_focus_if};

const AXES: [&str; 3] = ["x", "y", "z"];
const AXIS_NAMES: [&str; 3] = ["X", "Y", "Z"];
const IN_PLANE_AXES: [[&str; 2]; 3] = [["y", "z"], ["x", "z"], ["x", "y"]];
const PLANES: [(&str, &str); 3] = [("field-plane-x", "YZ"), ("field-plane-y", "XZ"), ("field-plane-z", "XY")];
const PREVIEW_POINTS_PER_AXIS: usize = 32;
const RAMP_STEPS: usize = 12;

pub(super) struct FieldView
{
    description: Value,
    slice: Value,
    image: Option<Rc<PlaneImage>>,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    component: usize,
    normal: usize,
    plane: usize,
    marker: usize,
    error: Option<String>,
    chart_focus: FocusHandle,
    marker_focus: [FocusHandle; 2],
    chart_anchor: ScrollAnchor,
    marker_anchor: ScrollAnchor,
    _scroll: [Subscription; 3],
}

impl FieldView
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let chart_focus = cx.focus_handle().tab_index(65).tab_stop(true);
        let marker_focus = [66, 67].map(|index| cx.focus_handle().tab_index(index).tab_stop(true));
        let chart_anchor = ScrollAnchor::for_handle(scroll.clone());
        let marker_anchor = ScrollAnchor::for_handle(scroll.clone());
        let subscriptions = [
            scroll_focus_if(&chart_focus, &chart_anchor, Window::last_input_was_keyboard, window, cx),
            scroll_focus_if(&marker_focus[0], &marker_anchor, Window::last_input_was_keyboard, window, cx),
            scroll_focus_if(&marker_focus[1], &marker_anchor, Window::last_input_was_keyboard, window, cx),
        ];
        Self {
            description: Value::Null,
            slice: Value::Null,
            image: None,
            bounds: Rc::default(),
            component: 0,
            normal: 2,
            plane: 0,
            marker: 0,
            error: None,
            chart_focus,
            marker_focus,
            chart_anchor,
            marker_anchor,
            _scroll: subscriptions,
        }
    }

    pub(super) fn reset(&mut self)
    {
        self.description = Value::Null;
        self.clear_slice();
        self.component = 0;
        self.normal = 2;
        self.plane = 0;
        self.error = None;
    }

    fn clear_slice(&mut self)
    {
        self.slice = Value::Null;
        self.image = None;
        self.bounds.set(None);
        self.marker = 0;
    }

    /// @brief 선택한 결과 고정 식별자로 기록 좌표와 첫 단면을 연다.
    pub(super) fn open(&mut self, project: &Project, detail: &Value)
    {
        if self.description.is_null()
        {
            match project.read_pinned_fields(&detail["source"], &detail["pin"], FieldQuery::Describe)
            {
                Ok(description) => self.description = description,
                Err(error) =>
                {
                    self.error = Some(error.to_string());
                    return;
                }
            }
            self.open_center(project, detail);
        }
    }

    fn components(&self) -> impl Iterator<Item = (&Value, &Value)>
    {
        array(&self.description["monitors"]).iter().flat_map(|monitor| {
            array(&monitor["components"]).iter().map(move |component| (monitor, component))
        })
    }

    fn open_center(&mut self, project: &Project, detail: &Value)
    {
        let plane = self.components().nth(self.component).map_or(0, |(_, component)| {
            array(&component["coordinates_mm"][AXES[self.normal]]).len() / 2
        });
        self.plane = plane;
        self.read_slice(project, detail);
    }

    fn read_slice(&mut self, project: &Project, detail: &Value)
    {
        self.clear_slice();
        let Some((monitor, component)) = self.components().nth(self.component) else
        {
            return;
        };
        let [u_axis, v_axis] = IN_PLANE_AXES[self.normal];
        let u_count = array(&component["coordinates_mm"][u_axis]).len();
        let v_count = array(&component["coordinates_mm"][v_axis]).len();
        let stride = u_count.max(v_count).div_ceil(PREVIEW_POINTS_PER_AXIS).max(1);
        let selection = json!({"monitor_id":monitor["monitor_id"],"frequency_index":0,"component":component["component"],
            "plane":{"normal_axis":AXES[self.normal],"index":self.plane},
            "roi":{"u_start":0,"u_count":u_count,"v_start":0,"v_count":v_count},"stride":stride});
        match project.read_pinned_fields(&detail["source"], &detail["pin"], FieldQuery::Page(&selection))
        {
            Ok(slice) => match PlaneImage::read(&slice)
            {
                Some(image) =>
                {
                    self.image = Some(Rc::new(image));
                    self.slice = slice;
                    self.error = None;
                }
                None => self.error = Some("봉인 단면의 좌표와 복소 표본 격자가 다릅니다.".to_owned()),
            },
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    pub(super) fn render(&self, conditions: Stateful<Div>, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = div().w_full().flex().flex_col().gap_2();
        if let Some(error) = &self.error
        {
            panel = panel.child(div().id("field-error").accessibility_id("field-error").role(Role::Alert)
                .aria_label(error.clone()).child(error.clone()));
        }
        if self.description["status"] == "unavailable"
        {
            return panel.child(super::empty::recording_status("field-state","내부 E/H 필드 미기록")).child(conditions);
        }
        let components = self.components().enumerate().map(|(index, (_, component))| {
            let name = component["label"].as_str().unwrap_or_default().to_owned();
            source_button(format!("field-component-{index}"), name, index, index == self.component)
                .tab_index(54 + index as isize)
                .on_click(action(cx, move |view, project| {
                    view.field.component = index;
                    view.field.open_center(project, &view.detail);
                }))
        });
        panel = panel.child(div().flex().flex_wrap().gap_2().children(components));
        let planes = PLANES.into_iter().enumerate().map(|(normal, (id, name))| {
            control(id, name, 60 + normal as isize).aria_selected(self.normal == normal)
                .when(self.normal == normal, |button| button.bg(rgb(0xe5eefc)))
                .on_click(action(cx, move |view, project| {
                    view.field.normal = normal;
                    view.field.open_center(project, &view.detail);
                }))
        });
        panel = panel.child(div().flex().flex_wrap().gap_2().children(planes));
        let (Some(image), Some((monitor, component))) = (&self.image, self.components().nth(self.component)) else
        {
            return panel.child(conditions);
        };
        let frequency = self.slice["frequency_hz"].as_f64().unwrap_or_default() / 1e9;
        let axis = AXIS_NAMES[self.normal];
        let position = self.slice["normal_position_mm"].as_f64().unwrap_or_default();
        let plane_count = array(&component["coordinates_mm"][AXES[self.normal]]).len();
        let name = component["label"].as_str().unwrap_or_default();
        let unit = match monitor["unit"].as_str()
        {
            Some("V*s/m") => "V·s/m",
            Some("A*s/m") => "A·s/m",
            Some(unit) => unit,
            None => "",
        };
        let [u, v] = image.counts();
        let stride = self.slice["selection"]["stride"].as_u64().unwrap_or_default();
        let [u_axis, v_axis] = IN_PLANE_AXES[self.normal].map(str::to_ascii_uppercase);
        let extent = format!("{u_axis} {}…{} mm · {v_axis} {}…{} mm",
            image.u[0], image.u[u - 1], image.v[0], image.v[v - 1]);
        let caption = format!("{name} 단면 · {axis} {position} mm · 기록 표본 {u}×{v} · {extent}");
        let graph = div().flex_1().min_w(px(300.)).flex().flex_col().gap_2()
            .child(status("field-extent", extent))
            .child(status("field-axis-directions", format!("오른쪽 +{u_axis} · 위쪽 +{v_axis}")))
            .child(self.heatmap(image.clone(), caption, cx))
            .child(status("field-scale", format!("단면 크기 축 0 … {:.8e} {unit}", image.peak)))
            .child(div().flex().items_center().gap_2()
                .child(status("field-scale-minimum", "0".to_owned()))
                .child(div().flex().flex_1().h(px(8.)).children((0..RAMP_STEPS)
                    .map(|index| div().flex_1().bg(heat(index as f64 / (RAMP_STEPS - 1) as f64)))))
                .child(status("field-scale-maximum", "1".to_owned())));
        panel
            .child(div().flex().flex_wrap().items_center().gap_2()
                .child(status("field-plane", format!("{name} · {axis} {position} mm · {} / {plane_count}", self.plane + 1)))
                .when(plane_count > 1, |line| line
                    .child(control("field-plane-prev", "이전 단면", 63).on_click(action(cx, move |view, project| {
                        view.field.plane = (view.field.plane + plane_count - 1) % plane_count;
                        view.field.read_slice(project, &view.detail);
                    })))
                    .child(control("field-plane-next", "다음 단면", 64).on_click(action(cx, move |view, project| {
                        view.field.plane = (view.field.plane + 1) % plane_count;
                        view.field.read_slice(project, &view.detail);
                    })))))
            .child(status("field-frequency", format!("기록 {frequency:.9} GHz · {u}×{v} 표본 · 격자 간격 {stride}칸")))
            .child(div().id("field-figure-area").anchor_scroll(Some(self.chart_anchor.clone()))
                .flex().flex_wrap().items_start().gap_3().child(graph).child(conditions))
            .child(self.sample(image, unit, cx))
    }

    fn heatmap(&self, image: Rc<PlaneImage>, caption: String, cx: &mut Context<Workspace>) -> Div
    {
        let bounds_slot = self.bounds.clone();
        let marker = self.marker;
        div().child(div().id("field-heatmap").accessibility_id("field-heatmap")
            .role(Role::Image).aria_label(caption).track_focus(&self.chart_focus)
            .w_full().h(px(250.)).bg(rgb(0xf3f7fb))
            .border_1().border_color(rgb(0xd0d8e3)).focus(|style| style.border_color(rgb(0x125ca5)))
            .on_click(cx.listener(|workspace, event: &ClickEvent, _, cx| {
                if let ClickEvent::Mouse(event) = event
                {
                    workspace.update_results(|view, _| view.field.pick(event.up.position));
                    cx.notify();
                }
            }))
            .child(canvas(move |bounds, _, _| bounds_slot.set(Some(bounds)), move |bounds, _, window, _| {
                image.paint(window, bounds, marker);
            }).size_full()))
    }

    fn pick(&mut self, pointer: Point<Pixels>)
    {
        if let (Some(image), Some(bounds)) = (&self.image, self.bounds.get())
        {
            let u = image.u_edges.windows(2).position(|span| image.x(bounds, span[0]) <= pointer.x && pointer.x <= image.x(bounds, span[1]));
            let v = image.v_edges.windows(2).position(|span| image.y(bounds, span[1]) <= pointer.y && pointer.y <= image.y(bounds, span[0]));
            if let (Some(u), Some(v)) = (u, v)
            {
                self.marker = v * image.u_count() + u;
            }
        }
    }

    fn sample(&self, image: &PlaneImage, unit: &str, cx: &mut Context<Workspace>) -> Div
    {
        let [columns, rows] = image.counts();
        let u = self.marker % columns;
        let v = self.marker / columns;
        let total = columns * rows;
        let coord = |key: &str, index: usize| self.slice[key][index].as_f64().unwrap_or_default();
        let u_axis = self.slice["u_axis"].as_str().unwrap_or_default().to_uppercase();
        let v_axis = self.slice["v_axis"].as_str().unwrap_or_default().to_uppercase();
        let coordinate = format!("{u_axis} {} mm · {v_axis} {} mm · {} / {total}",
            coord("u_coordinates_mm", u), coord("v_coordinates_mm", v), self.marker + 1);
        let values = &self.slice["values_ri"][v][u];
        let sample = match (values[0].as_f64(), values[1].as_f64())
        {
            (Some(real), Some(imaginary)) => format!("{real:.8e} {imaginary:+.8e}j {unit}"),
            _ => "유한한 복소 표본 미기록".to_owned(),
        };
        let phase = self.slice["phase_deg"][v][u].as_f64()
            .map_or_else(|| "위상 미정".to_owned(), |degree| format!("위상 {degree:.8}°"));
        let magnitude = self.slice["magnitude"][v][u].as_f64()
            .map_or_else(|| "크기 미정".to_owned(), |value| format!("크기 {value:.8e} {unit}"));
        div().child(div().id("field-marker-area").accessibility_id("field-marker-area")
            .role(Role::Group).aria_label("기록한 필드 표본")
            .anchor_scroll(Some(self.marker_anchor.clone())).flex().flex_col().gap_2()
            .child(div().flex().flex_wrap().gap_2().items_center()
                .child(status("field-marker-coordinates", coordinate))
                .when(total > 1, |line| line
                    .child(control("field-marker-prev", "이전 표본", 66).track_focus(&self.marker_focus[0]).on_click(action(cx, move |view, _| {
                        view.field.marker = (view.field.marker + total - 1) % total;
                    })))
                    .child(control("field-marker-next", "다음 표본", 67).track_focus(&self.marker_focus[1]).on_click(action(cx, move |view, _| {
                        view.field.marker = (view.field.marker + 1) % total;
                    })))))
            .child(status("field-marker-value", sample))
            .child(status("field-marker-magnitude", magnitude))
            .child(status("field-marker-phase", phase)))
    }
}

struct PlaneImage
{
    u: Vec<f64>,
    v: Vec<f64>,
    u_edges: Vec<f64>,
    v_edges: Vec<f64>,
    magnitude: Vec<Vec<Option<f64>>>,
    peak: f64,
}

impl PlaneImage
{
    fn read(slice: &Value) -> Option<Self>
    {
        let u: Vec<f64> = serde_json::from_value(slice["u_coordinates_mm"].clone()).ok()?;
        let v: Vec<f64> = serde_json::from_value(slice["v_coordinates_mm"].clone()).ok()?;
        let magnitude: Vec<Vec<Option<f64>>> = serde_json::from_value(slice["magnitude"].clone()).ok()?;
        let peak = slice["color_range"][1].as_f64()?;
        if magnitude.len() != v.len() || !magnitude.iter().all(|row| row.len() == u.len())
        {
            return None;
        }
        Some(Self { u_edges: edges(&u)?, v_edges: edges(&v)?, u, v, magnitude, peak })
    }

    fn counts(&self) -> [usize; 2]
    {
        [self.u_count(), self.v_edges.len() - 1]
    }

    fn u_count(&self) -> usize
    {
        self.u_edges.len() - 1
    }

    fn scale(&self, bounds: Bounds<Pixels>) -> f64
    {
        let limits = [(&self.u_edges, bounds.size.width), (&self.v_edges, bounds.size.height)];
        limits.into_iter().filter(|(edges, _)| edges.len() > 2)
            .map(|(edges, pixels)| f64::from(pixels - px(20.)) / (edges[edges.len() - 1] - edges[0]))
            .reduce(f64::min).unwrap_or(1.).max(0.)
    }

    fn x(&self, bounds: Bounds<Pixels>, coordinate: f64) -> Pixels
    {
        let center = f64::midpoint(self.u_edges[0], self.u_edges[self.u_count()]);
        bounds.center().x + self.offset(bounds, coordinate - center, self.u.len())
    }

    fn y(&self, bounds: Bounds<Pixels>, coordinate: f64) -> Pixels
    {
        let center = f64::midpoint(self.v_edges[0], self.v_edges[self.v_edges.len() - 1]);
        bounds.center().y - self.offset(bounds, coordinate - center, self.v.len())
    }

    /// @brief 한 위치만 기록된 축은 화면 표식의 폭으로 표시한다.
    fn offset(&self, bounds: Bounds<Pixels>, distance: f64, count: usize) -> Pixels
    {
        let scale = if count == 1 { 16. } else { self.scale(bounds) };
        px((distance * scale) as f32)
    }

    fn paint(&self, window: &mut Window, bounds: Bounds<Pixels>, marker: usize)
    {
        for (v, row) in self.magnitude.iter().enumerate()
        {
            let bottom = self.y(bounds, self.v_edges[v]);
            let top = self.y(bounds, self.v_edges[v + 1]);
            for (u, value) in row.iter().enumerate()
            {
                let left = self.x(bounds, self.u_edges[u]);
                let right = self.x(bounds, self.u_edges[u + 1]);
                let color = value.map_or_else(|| rgb(0xb9bec6), |magnitude| {
                    heat(if self.peak > 0. { magnitude / self.peak } else { 0. })
                });
                window.paint_quad(fill(Bounds::new(point(left, top), size(right - left, bottom - top)), color));
            }
        }
        let u = marker % self.u_count();
        let v = marker / self.u_count();
        let center = point(self.x(bounds, self.u[u]), self.y(bounds, self.v[v]));
        window.paint_quad(fill(Bounds::new(center - point(px(4.), px(4.)), size(px(8.), px(8.))), rgb(0xffffff)));
        window.paint_quad(fill(Bounds::new(center - point(px(2.), px(2.)), size(px(4.), px(4.))), rgb(0x1a2935)));
    }
}

fn edges(coordinates: &[f64]) -> Option<Vec<f64>>
{
    let first = *coordinates.first()?;
    let last = *coordinates.last()?;
    let low_gap = coordinates.get(1).map_or(1., |value| value - first);
    let high_gap = coordinates.iter().rev().nth(1).map_or(1., |value| last - value);
    Some(std::iter::once(first - low_gap / 2.)
        .chain(coordinates.windows(2).map(|pair| f64::midpoint(pair[0], pair[1])))
        .chain([last + high_gap / 2.]).collect())
}

fn heat(level: f64) -> gpui::Rgba
{
    let level = level.clamp(0., 1.);
    let channel = |first, last| (first + (last - first) * level) as u32;
    rgb(channel(225., 14.) << 16 | channel(237., 99.) << 8 | channel(249., 177.))
}

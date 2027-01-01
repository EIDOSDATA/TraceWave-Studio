//! @brief 고정한 복소 회로망 채널과 기록 주파수의 정확한 마커를 표시한다.

use gpui::{
    Bounds, ClickEvent, Context, Div, Entity, FocusHandle, Hsla, KeyDownEvent, Pixels, Point, Role, ScrollHandle, Subscription, Window,
    canvas, div, fill, point, prelude::*, px, rems, rgb, size,
};
use serde_json::Value;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;
use tracewave_core::{ComparisonPoint, PinnedResultQuery, Project};

use super::{array, source_conditions, status};
use crate::note::Note;
use crate::scroll_target::Target;
use crate::workspace::{FocusTarget, Workspace, stroke};

mod angular;
mod markers;
mod navigation;
mod overlays;
mod selection;

pub(super) use angular::angular_plot;
pub(super) use navigation::marker_index;
pub(super) use overlays::{OverlayLine, OverlayMarker, overlay_plot};

#[cfg(test)]
mod tests;

use super::sample_cursor::PAGE_SIZE;
const MODES: [(&str, &str); 4] = [
    ("크기 dB", "magnitude_db"), ("선형 크기", "magnitude"),
    ("위상 °", "phase_deg"), ("군지연 ns", "group_delay_ns"),
];

/// @brief 축 단위와 현재 표본 순번도 차트 초점의 노출 범위에 포함한다.
fn chart_height(viewport: Pixels) -> Pixels
{
    (viewport - px(164.)).clamp(px(96.), px(248.))
}

/// @brief 비교할 때는 두 그래프 모두 축과 표본 행의 자리를 남기고 기존 최대 높이는 유지한다.
fn comparison_height(viewport: Pixels) -> Pixels
{
    chart_height(viewport).min(px(205.))
}

/// @brief 측정 기록을 지정한 비교는 원본 표본 번호와 복소 차이 두 줄을 추가로 노출한다.
fn measured_height(viewport: Pixels) -> Pixels
{
    (viewport - px(210.)).clamp(px(96.), px(205.))
}

/// @brief 음수 부호와 소수 자릿수까지 포함한 눈금 열 너비를 앱 배율과 함께 바뀌는 rem으로 정한다.
fn axis_rems(ticks: &[f64]) -> f32
{
    let length = ticks.iter().map(|&value| axis_number(value).len()).max().unwrap_or_default();
    (length as f32 * 0.5 + 0.25).max(4.125)
}

pub(super) struct NetworkView
{
    page: Value,
    exact: Value,
    fixed: BTreeMap<[usize; 2], BTreeMap<u64, Value>>,
    input: Entity<Note>,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    channel: [usize; 2],
    mode: usize,
    marker: usize,
    chart_focus: FocusTarget,
    controls: [FocusTarget; 7],
    viewport: ScrollHandle,
    marker_focus: [Target; 3],
    lookup: uuid::Uuid,
    _input_edit: Subscription,
    query: Option<String>,
    error: Option<(usize, String)>,
    marker_error: Option<String>,
}

impl NetworkView
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let input = cx.new(|cx| {
            let mut note = Note::new("network-exact-frequency", "정확한 주파수 Hz", cx);
            note.focus = note.focus.tab_index(74);
            note
        });
        let field_focus = input.read(cx).focus.clone();
        let marker_focus = [
            Target::new(field_focus, window, cx),
            Target::new(cx.focus_handle().tab_index(75).tab_stop(true), window, cx),
            Target::new(cx.focus_handle().tab_index(76).tab_stop(true), window, cx),
        ];
        let input_edit = cx.observe(&input, |_, _, cx| cx.notify());
        Self {
            page: Value::Null,
            exact: Value::Null,
            fixed: BTreeMap::new(),
            input,
            bounds: Rc::default(),
            channel: [0, 0],
            mode: 0,
            marker: 0,
            chart_focus: FocusTarget::new(66, window, cx),
            controls: std::array::from_fn(|index| FocusTarget::new(67 + index as isize, window, cx)),
            viewport: scroll.clone(),
            marker_focus,
            lookup: uuid::Uuid::new_v4(),
            _input_edit: input_edit,
            query: None,
            error: None,
            marker_error: None,
        }
    }

    pub(super) fn reset(&mut self)
    {
        self.channel = [0, 0];
        self.page = Value::Null;
        self.exact = Value::Null;
        self.query = None;
        self.fixed.clear();
        self.bounds.set(None);
        self.marker = 0;
        self.error = None;
        self.marker_error = None;
    }

    pub(super) fn open(&mut self, project: &Project, detail: &Value)
    {
        if self.page.is_null()
        {
            let index = self.error.as_ref().map_or(0, |(index, _)| *index);
            self.read(project, detail, index);
        }
    }

    fn choose_port(&mut self, project: &Project, detail: &Value, axis: usize, count: usize)
    {
        self.channel[axis] = (self.channel[axis] + 1) % count;
        self.exact = Value::Null;
        self.query = None;
        self.marker_error = None;
        self.read(project, detail, 0);
    }

    /// @brief 입력한 Hz가 원본 표본과 일치할 때만 마커를 표시한다.
    fn find_exact(&mut self, project: &Project, detail: &Value, input: &str)
    {
        self.exact = Value::Null;
        self.marker_focus[1].request();
        self.lookup = uuid::Uuid::new_v4();
        self.query = Some(input.trim().to_owned());
        self.marker_error = None;
        let Some(frequency_hz) = input.parse::<f64>().ok().filter(|value| value.is_finite() && *value >= 0.) else
        {
            self.marker_error = Some("0 이상의 주파수를 Hz로 입력하십시오.".to_owned());
            return;
        };
        let query = PinnedResultQuery::Marker { channel: self.channel, frequency_hz };
        match project.read_pinned_result(&detail["source"], &detail["pin"], query)
        {
            Ok(value) => self.exact = value,
            Err(error) => self.marker_error = Some(error.to_string()),
        }
    }

    /// @brief 현재 회로망 채널에 내보낼 고정 마커가 있는지 확인한다.
    pub(super) fn marker_selection(&self) -> Option<([usize; 2], Vec<u64>)>
    {
        if self.error.is_some()
        {
            return None;
        }
        let points = self.fixed.get(&self.channel).filter(|points| !points.is_empty())?;
        Some((self.channel, points.keys().copied().collect()))
    }

    /// @brief 열린 결과와 채널을 고정한 마커 표를 코어의 외부 파일 게시에 넘긴다.
    pub(super) fn prepare_marker_export(&self, project: &Project, detail: &Value)
        -> tracewave_core::Result<tracewave_core::PreparedResultExport>
    {
        let frequencies = self.fixed.get(&self.channel).into_iter()
            .flat_map(|points| points.keys().map(|bits| f64::from_bits(*bits))).collect();
        project.prepare_marker_export(&detail["source"], &detail["pin"], self.channel, frequencies)
    }

    /// @brief 열린 결과의 현재 채널에 원본 기록 표본을 고정한다.
    fn fix_exact(&mut self)
    {
        let sample = &self.exact["point"];
        if let Some(frequency) = sample["frequency_hz"].as_f64()
        {
            self.fixed.entry(self.channel).or_default()
                .entry(frequency.to_bits()).or_insert_with(|| sample.clone());
        }
    }

    pub(super) fn render(&self, detail: &Value, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let [output, input] = self.channel;
        let context = format!("network-{output}-{input}");
        let panel = div().id(super::workbench::command_group(detail, &context))
            .w_full().min_w_0().flex().flex_col().gap_2();
        if let Some((index, message)) = &self.error
        {
            return panel.child(self.recovery(*index, message, cx));
        }
        let samples = array(&self.page["samples"]);
        let Some(sample) = samples.get(self.marker) else
        {
            return panel.child(status("network-no-sample", "표시할 기록 표본이 없습니다.".to_owned()));
        };
        let descriptor = &detail["descriptor"];
        let names = array(&descriptor["port_names"]);
        let [row, column] = self.channel;
        let kind = self.page["parameter_kind"].as_str().unwrap_or_default();
        let is_s = kind == "S";
        let mode = if !is_s && self.mode == 0 { 1 } else { self.mode };
        let (mode_name, field) = MODES[mode];
        let channel = navigation::channel_name(kind, self.channel);
        let ports = format!("{channel} · 출력 {} · 입력 {}",
            names[row].as_str().unwrap_or("미정"), names[column].as_str().unwrap_or("미정"));
        let offset = self.page["offset"].as_u64().unwrap_or_default() as usize;
        let next = self.page["next_offset"].as_u64();
        let total = self.page["total"].as_u64().unwrap_or_default();
        let count = names.len();
        let plot = Plot::new(samples, field);
        let [low, high] = plot.vertical;
        let mode_text = format!("{mode_name} · 축 {} ~ {}", axis_number(low), axis_number(high));
        let panel = panel.child(self.channel_controls(ports, count, mode_text, cx));
        let chart_name = format!("{channel} {mode_name} · 표본 {}~{}번 · 총 {total}개 · 선택 {} Hz · {}",
            offset + 1, offset + samples.len(), sample["frequency_hz"], metric_text(sample, mode, descriptor));
        let bounds = self.bounds.clone();
        let marker = self.marker;
        let fixed: Vec<_> = self.fixed.get(&self.channel).into_iter().flat_map(|points| points.keys().copied()).collect();
        let first = plot.points[0].0 / 1e9;
        let last = plot.points[plot.points.len() - 1].0 / 1e9;
        let x_ticks = axis_ticks(plot.horizontal);
        let height = chart_height(self.viewport.bounds().size.height);
        let y_ticks = vertical_ticks(plot.vertical, height);
        let chart = div().id("network-chart").accessibility_id("network-chart")
            .role(Role::Image).aria_label(chart_name)
            .track_focus(&self.chart_focus.handle()).w_full().h(height).bg(rgb(0xffffff)).border_1().border_color(rgb(0xd0d8e3))
            .focus(|style| style.border_color(rgb(0x125ca5)))
            .on_key_down(cx.listener(|workspace, event: &KeyDownEvent, _, cx|
            {
                if !event.keystroke.modifiers.modified()
                    && workspace.update_results(|view, project| view.network.move_marker(project, &view.detail, &event.keystroke.key)) == Some(true)
                {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_click(cx.listener(|workspace, event: &ClickEvent, window, cx|
            {
                if let ClickEvent::Mouse(event) = event
                {
                    if let Some(focus) = workspace.update_results(|view, project|
                    {
                        view.network.pick(project, &view.detail, event.up.position.x);
                        view.network.chart_focus.handle()
                    })
                    {
                        focus.focus(window, cx);
                    }
                    cx.notify();
                }
            }))
            .child(canvas(move |box_bounds, _, _| bounds.set(Some(chart_frame(box_bounds))), move |bounds, _, window, _| {
                plot.paint(window, chart_frame(bounds), marker, &fixed, mode == 2);
            }).size_full());
        let axes = div().flex().flex_col().gap_1()
            .child(status("network-y-units", format!("{channel} · {mode_name}")))
            .child(div().flex().gap_1()
                .child(div().w(px(60.)).flex_none().flex().flex_col().py_2()
                    .when(y_ticks.len() > 1, |axis| axis.justify_between())
                    .when(y_ticks.len() == 1, |axis| axis.justify_center())
                    .children(y_ticks.into_iter().rev().enumerate().map(|(index, value)|
                        status(format!("network-y-tick-{index}"), axis_number(value)).text_xs().whitespace_nowrap())))
                .child(div().flex_1().min_w_0().child(chart)))
            .child(div().ml(px(60.)).px_2().flex()
                .when(x_ticks.len() > 1, |axis| axis.justify_between())
                .when(x_ticks.len() == 1, |axis| axis.justify_center())
                .children(x_ticks.into_iter().enumerate().map(|(index, value)|
                    status(format!("network-x-tick-{index}"), axis_number(value / 1e9)).text_xs().whitespace_nowrap())))
            .child(status("network-frequency-span", format!("주파수 {first:.9}–{last:.9} GHz · 표본 {}~{}번 · 총 {total}개",
                offset + 1, offset + samples.len())));
        let chart = div().id("network-chart-area").min_w_0().w_full().flex().flex_col().gap_2()
            .child(axes).child(self.sample_controls(offset, next, total, cx));
        panel.child(self.chart_focus.track_input(chart))
            .child(self.marker_panel(sample, descriptor, mode, cx))
    }

    /// @brief 실제 표본이 보일 때만 원본 선택 후 차트로 이동한다.
    pub(super) fn chart_handle(&self) -> Option<FocusHandle>
    {
        array(&self.page["samples"]).get(self.marker).map(|_| self.chart_focus.handle())
    }

    /// @brief 현재 채널의 입출력 포트와 표본에서 사용한 기준 임피던스를 표시한다.
    pub(super) fn properties(&self, detail: &Value, identity: Div) -> Div
    {
        let Some(sample) = array(&self.page["samples"]).get(self.marker) else
        {
            return div().p_3().child(identity);
        };
        let names = array(&detail["descriptor"]["port_names"]);
        let [row, column] = self.channel;
        let port = |index: usize| format!("{} (Z0 {})", names[index].as_str().unwrap_or("미정"), impedance(&sample["z0_ohm"][index]));
        let reference = if row == column
        {
            format!("포트 {}", port(row))
        }
        else
        {
            format!("출력 포트 {} · 입력 포트 {}", port(row), port(column))
        };
        div().min_w_0().child(source_conditions("network", detail, identity, reference)
            .w_full().border_0().bg(rgb(0xffffff)).p_3()
            .child(status("network-reference-frequency", format!("선택 주파수 {} Hz", sample["frequency_hz"]))))
    }

    fn pick(&mut self, project: &Project, detail: &Value, x: Pixels)
    {
        let samples = array(&self.page["samples"]);
        if let (Some(bounds), Some(first), Some(last)) = (self.bounds.get(), samples.first(), samples.last())
        {
            let read = |sample: &Value| sample["frequency_hz"].as_f64().unwrap_or_default();
            let fraction = (f64::from(x - bounds.left()) / f64::from(bounds.size.width)).clamp(0., 1.);
            let frequency = read(first) + (read(last) - read(first)) * fraction;
            if let Some(index) = samples.iter().min_by(|a, b|
                (read(a) - frequency).abs().total_cmp(&(read(b) - frequency).abs()))
                .and_then(|sample| sample["index"].as_u64())
                .and_then(|index| usize::try_from(index).ok())
            {
                self.read(project, detail, index);
            }
        }
    }

}

fn alert(id: &'static str, error: &str) -> gpui::Stateful<Div>
{
    let text = error.to_owned();
    div().id(id).accessibility_id(id).role(Role::Alert).aria_label(text.clone()).child(text)
}

pub(super) fn sample_state(value: &Value) -> &'static str
{
    match value.as_str()
    {
        Some("valid") => "기록",
        Some("singular") => "특이값",
        Some("ill_conditioned") => "조건 불량",
        Some("nonfinite") => "유한값 없음",
        Some("outside_validity") => "유효 범위 밖",
        Some("unsupported") => "미지원",
        _ => "미기록",
    }
}

fn metric_text(sample: &Value, mode: usize, descriptor: &Value) -> String
{
    let unit = match mode
    {
        0 => "dB",
        2 => "°",
        3 => "ns",
        _ => match descriptor["unit"].as_str()
        {
            Some("ohm") => "Ω",
            Some("S") => "S",
            _ => "",
        },
    };
    let key = MODES[mode].1;
    if let Some(value) = sample[key].as_f64()
    {
        return format!("{} {unit}", scalar(value)).trim_end().to_owned();
    }
    if sample["magnitude_db_state"] == "negative_infinity" && mode == 0
    {
        return "−∞ dB".to_owned();
    }
    "미정".to_owned()
}

pub(super) fn complex_text(real: &Value, imaginary: &Value) -> String
{
    match (real.as_f64(), imaginary.as_f64())
    {
        (Some(real), Some(imaginary)) => format!("{real:.8e} {imaginary:+.8e}j"),
        _ => "미기록".to_owned(),
    }
}

pub(super) fn scalar(value: f64) -> String
{
    let magnitude = value.abs();
    if magnitude >= 1e7 || (0. < magnitude && magnitude < 1e-6)
    {
        format!("{value:.8e}")
    }
    else
    {
        format!("{value:.8}")
    }
}

pub(super) fn impedance(pair: &Value) -> String
{
    match (pair[0].as_f64(), pair[1].as_f64())
    {
        (Some(real), Some(0.)) => format!("{real} Ω"),
        (Some(real), Some(imaginary)) => format!("{real} {imaginary:+}j Ω"),
        _ => "미정".to_owned(),
    }
}

struct Plot
{
    points: Vec<(f64, Option<f64>)>,
    horizontal: [f64; 2],
    vertical: [f64; 2],
}

impl Plot
{
    fn new(samples: &[Value], field: &str) -> Self
    {
        let points = samples.iter().map(|sample|
            (sample["frequency_hz"].as_f64().unwrap_or_default(), sample[field].as_f64())).collect();
        Self::from_points(points)
    }

    fn from_points(points: Vec<(f64, Option<f64>)>) -> Self
    {
        let horizontal = [points[0].0, points[points.len() - 1].0];
        let vertical = points.iter().filter_map(|(_, value)| *value)
            .fold([0.0_f64, 0.0_f64], |[min, max], value| [min.min(value), max.max(value)]);
        Self { points, horizontal, vertical }
    }

    fn paint(&self, window: &mut Window, bounds: Bounds<Pixels>, marker: usize, fixed: &[u64], phase: bool)
    {
        Self::grid(window, bounds);
        for tick in axis_ticks(self.horizontal)
        {
            let x = self.project(bounds, tick, 0.).x;
            stroke(window, [point(x, bounds.top()), point(x, bounds.bottom())].into_iter(), px(1.), rgb(0xe3eaf3).into());
        }
        self.trace(window, bounds, rgb(0x0866d8).into(), |a, b| !phase || (a - b).abs() <= 180., false);
        self.dots(window, bounds, rgb(0x0866d8).into());
        for &(frequency, value) in &self.points
        {
            if fixed.binary_search(&frequency.to_bits()).is_ok()
            {
                self.paint_marker(window, bounds, frequency, value, rgb(0x7540ad).into());
            }
        }
        let (frequency, value) = self.points[marker];
        self.paint_marker(window, bounds, frequency, value, rgb(0xb46417).into());
    }

    fn paint_marker(&self, window: &mut Window, bounds: Bounds<Pixels>, frequency: f64, value: Option<f64>, color: Hsla)
    {
        let x = self.project(bounds, frequency, 0.).x;
        stroke(window, [point(x, bounds.top()), point(x, bounds.bottom())].into_iter(), px(1.), color);
        if let Some(value) = value
        {
            let center = self.project(bounds, frequency, value);
            window.paint_quad(fill(Bounds::new(center - point(px(3.), px(3.)), size(px(6.), px(6.))), rgb(0x125ca5)));
        }
    }

    fn project(&self, bounds: Bounds<Pixels>, frequency: f64, value: f64) -> Point<Pixels>
    {
        point(at_fraction(frequency, self.horizontal) * bounds.size.width + bounds.left(),
            bounds.bottom() - at_fraction(value, self.vertical) * bounds.size.height)
    }

    fn grid(window: &mut Window, bounds: Bounds<Pixels>)
    {
        for part in 0..=4
        {
            let y = bounds.top() + bounds.size.height * (part as f32 / 4.);
            stroke(window, [point(bounds.left(), y), point(bounds.right(), y)].into_iter(), px(1.), rgb(0xdbe4ee).into());
        }
    }

    fn trace(&self, window: &mut Window, bounds: Bounds<Pixels>, color: Hsla, join: impl Fn(f64, f64) -> bool, dashed: bool)
    {
        for adjacent in self.points.windows(2)
        {
            if let [(first, Some(a)), (second, Some(b))] = adjacent
                && join(*a, *b)
            {
                let start = self.project(bounds, *first, *a);
                let end = self.project(bounds, *second, *b);
                if dashed
                {
                    dash(window, start, end, color);
                }
                else
                {
                    stroke(window, [start, end].into_iter(), px(2.), color);
                }
            }
        }
    }

    fn dots(&self, window: &mut Window, bounds: Bounds<Pixels>, color: Hsla)
    {
        for (frequency, value) in &self.points
        {
            if let Some(value) = value
            {
                let center = self.project(bounds, *frequency, *value);
                window.paint_quad(fill(Bounds::new(center - point(px(1.5), px(1.5)), size(px(3.), px(3.))), color));
            }
        }
    }
}

/// @brief 선택한 주파수와 실제 그래프 안쪽의 위치를 비교표에 연결한다.
pub(super) struct ComparisonMarker
{
    pub(super) index: usize,
    pub(super) caption: String,
    pub(super) bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

/// @brief 공통 주파수 수와 유한한 크기를 그릴 수 있는 표본 수를 혼동하지 않는다.
pub(super) fn comparison_plot(
    points: &[ComparisonPoint], unit: &str, focus: &FocusHandle, marker: Option<ComparisonMarker>, viewport: Pixels,
) -> Div
{
    let right = if marker.is_some()
    {
        "비교 B 표시"
    }
    else
    {
        "비교 B 공통 표본"
    };
    let height = if marker.is_some() { measured_height(viewport) } else { comparison_height(viewport) };
    plot_series(points, unit, [Some("기준 A"), Some(right)],
        ["comparison-plot-state", "comparison-plot-range", "comparison-traces"], Some(focus), marker, height)
}

pub(super) fn comparison_plot_named(points: &[ComparisonPoint], unit: &str, names: [&str; 2]) -> Div
{
    magnitude_plot(points, unit, names.map(Some), ["comparison-plot-state", "comparison-plot-range", "comparison-traces"], None)
}

/// @brief 단위가 다른 원본과 후보를 각각의 물리량 축으로 표시한다.
pub(super) fn transform_plot(points: &[ComparisonPoint], units: [&str;2]) -> Div
{
    let labels = ["원본","변환 후보"];
    if units[0] == units[1]
    {
        return magnitude_plot(points,units[0],labels.map(Some),
            ["network-transform-plot-state","network-transform-plot-range","network-transform-traces"], None);
    }
    let keys = [["network-transform-source-plot-state","network-transform-source-plot-range","network-transform-source-traces"],
        ["network-transform-target-plot-state","network-transform-target-plot-range","network-transform-target-traces"]];
    div().flex().gap_3().children((0..2).map(|index| {
        let samples = points.iter().map(|point| {
            let mut magnitude = [None;2];
            magnitude[index] = point.magnitude[index];
            ComparisonPoint {frequency_hz:point.frequency_hz,magnitude}
        }).collect::<Vec<_>>();
        let mut names = [None;2];
        names[index] = Some(labels[index]);
        div().min_w_0().flex_1().child(magnitude_plot(&samples, units[index], names, keys[index], None))
    }))
}

/// @brief 선택 동작을 제공하지 않는 궤적은 기존 범례와 초점을 유지한다.
pub(super) fn magnitude_plot(
    points: &[ComparisonPoint], unit: &str, names: [Option<&str>; 2],
    ids: [&'static str; 3], target: Option<(&FocusTarget, Pixels)>,
) -> Div
{
    let Some((focus, viewport)) = target else
    {
        return plot_series(points, unit, names, ids, None, None, px(205.));
    };
    // 현재 쪽의 범례와 축을 함께 읽고, 화면이 좁으면 본문 높이에 맞춰 그래프를 줄인다.
    let plot = plot_series(points, unit, names, ids, Some(&focus.handle()), None, comparison_height(viewport));
    focus.track_input_section(plot)
}

/// @brief 두 원본을 같은 축에 놓고 빠진 주파수에서는 비교 궤적을 끊는다.
fn plot_series(
    points: &[ComparisonPoint], unit: &str, names: [Option<&str>; 2],
    [empty, range_id, plot_id]: [&'static str; 3], focus: Option<&FocusHandle>, marker: Option<ComparisonMarker>,
    height: Pixels,
) -> Div
{
    if points.is_empty()
    {
        return div();
    }
    let count = |index: usize| points.iter().filter(|point| point.magnitude[index].is_some()).count();
    let counts = [count(0), count(1)];
    if counts == [0, 0]
    {
        let name = names.into_iter().flatten().collect::<Vec<_>>().join(" · ");
        return div().child(status(empty, format!("{name} · 축에 표시할 유한한 기록 표본이 없습니다.")));
    }
    let line = |column| Plot::from_points(points.iter().map(|point| (point.frequency_hz, point.magnitude[column])).collect());
    let [mut a, mut b] = [line(0), line(1)];
    let [low, high] = points.iter().flat_map(|point| point.magnitude).flatten()
        .fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], value| [low.min(value), high.max(value)]);
    let span = high - low;
    let margin = if low == high { (low.abs() * 0.04).max(0.01) } else { span * 0.08 };
    let extend = |bound, amount| {
        let expanded: f64 = bound + amount;
        if expanded.is_finite() { expanded } else { bound }
    };
    let vertical = [extend(low, -margin), extend(high, margin)];
    a.vertical = vertical;
    b.vertical = vertical;
    let range = format!("{}…{} {unit}", scalar(vertical[0]), scalar(vertical[1])).trim_end().to_owned();
    let labels = names.into_iter().zip(counts).enumerate().filter_map(|(index,(name,count))| {
        let line = ["실선", "파선"][index];
        Some((index,format!("{} · {line} · {count}개",name?)))
    }).collect::<Vec<_>>();
    let legend = labels.iter().map(|(_,text)| text.as_str()).collect::<Vec<_>>().join(" · ");
    let [first, last] = a.horizontal.map(|frequency| frequency / 1e9);
    let frequency_span = if points.len() == 1
    {
        format!("주파수 {first:.9} GHz")
    }
    else
    {
        format!("주파수 {first:.9}–{last:.9} GHz")
    };
    let mut caption = format!("고정 원본 주파수 궤적 · {legend} · {frequency_span} · 크기 축 {range}");
    let selected = marker.as_ref().and_then(|marker| points.get(marker.index));
    let marked = selected.map(|point| (point.frequency_hz, point.magnitude[0]));
    let area = marker.map(|marker|
    {
        caption.push_str(&format!(" · {}", marker.caption));
        marker.bounds
    });
    let horizontal_ticks = axis_ticks(a.horizontal);
    let vertical_ticks = vertical_ticks(vertical, height);
    let axis_width = axis_rems(&vertical_ticks);
    let blue = rgb(0x0866d8);
    let orange = rgb(0xb46417);
    let chart = div().id(plot_id).accessibility_id(plot_id).role(Role::Image).aria_label(caption)
        .w_full().h(height).bg(rgb(0xffffff)).border_1().border_color(rgb(0xd0d8e3))
        .when_some(focus, |chart, focus| chart.track_focus(focus).focus(|style| style.border_color(rgb(0x125ca5))))
        .when(marked.is_some(), |chart| chart.cursor_pointer())
        .child(canvas(move |bounds, _, _|
        {
            if let Some(area) = &area
            {
                area.set(Some(chart_frame(bounds)));
            }
        }, move |bounds, _, window, _|
        {
            let bounds = chart_frame(bounds);
            Plot::grid(window, bounds);
            a.trace(window, bounds, blue.into(), |_, _| true, false);
            a.dots(window, bounds, blue.into());
            b.trace(window, bounds, orange.into(), |_, _| true, true);
            b.dots(window, bounds, orange.into());
            if let Some((frequency, value)) = marked
            {
                a.paint_marker(window, bounds, frequency, value, rgb(0x654698).into());
            }
        }).size_full());
    let compact_record = marked.is_some() && height < px(205.);
    let mut view = div().flex().flex_col().gap_2().when(height < px(205.), |panel| panel.gap_1())
        .when(compact_record, |panel| panel.gap_0())
        .child(div().flex().flex_wrap().gap_4()
            .when(compact_record, |legend| legend.gap_0().gap_x_2())
            .children(labels.into_iter().map(|(index, text)| div().text_color([blue, orange][index]).child(text)))
            .child(status(range_id, format!("크기 축 {range}"))));
    if focus.is_some()
    {
        view = view.child(div().flex().gap_1()
            .child(div().w(rems(axis_width)).flex_none().flex().flex_col().justify_between().py_2()
                .children(vertical_ticks.into_iter().rev().enumerate().map(|(index, value)| {
                    status(format!("{plot_id}-y-{index}"), axis_number(value)).text_xs().whitespace_nowrap()
                })))
            .child(div().flex_1().min_w_0().child(chart)))
            .child(div().ml(rems(axis_width + 0.25)).px_2().flex()
                .when(horizontal_ticks.len() > 1, |axis| axis.justify_between())
                .when(horizontal_ticks.len() == 1, |axis| axis.justify_center())
                .children(horizontal_ticks.into_iter().enumerate().map(|(index, value)| {
                    status(format!("{plot_id}-x-{index}"), axis_number(value / 1e9)).text_xs().whitespace_nowrap()
                })))
            .child(status("comparison-frequency-span", frequency_span));
    }
    else
    {
        view = view.child(chart);
    }
    view
}

fn dash(window: &mut Window, from: Point<Pixels>, to: Point<Pixels>, color: Hsla)
{
    let segment = to - from;
    let length = f64::from(segment.x).hypot(f64::from(segment.y));
    let pieces = (length / 9.).ceil().max(1.) as u32;
    for index in 0..pieces
    {
        let start = index as f32 / pieces as f32;
        let end = (index as f32 + 0.58) / pieces as f32;
        stroke(window, [from + segment * start, from + segment * end].into_iter(), px(2.), color);
    }
}

fn at_fraction(value: f64, range: [f64; 2]) -> f32
{
    let [low, high] = range;
    if high == low
    {
        return 0.5;
    }
    let width = high - low;
    if width.is_finite()
    {
        ((value - low) / width) as f32
    }
    else
    {
        ((value * 0.5 - low * 0.5) / (high * 0.5 - low * 0.5)) as f32
    }
}

fn axis_number(value: f64) -> String
{
    if value == 0.
    {
        return "0".to_owned();
    }
    if !(1e-3..1e4).contains(&value.abs())
    {
        return format!("{value:.2e}");
    }
    format!("{value:.4}").trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn axis_ticks([low, high]: [f64; 2]) -> Vec<f64>
{
    if low == high
    {
        return vec![low];
    }
    (0..=4).map(|index| {
        let fraction = f64::from(index) / 4.;
        low * (1. - fraction) + high * fraction
    }).collect()
}

/// @brief 짧은 차트는 세로 눈금의 양 끝과 가운데를 남겨 단위가 겹치지 않게 한다.
fn vertical_ticks(range: [f64; 2], height: Pixels) -> Vec<f64>
{
    let ticks = axis_ticks(range);
    if height < px(148.)
    {
        return ticks.into_iter().step_by(2).collect();
    }
    ticks
}

fn chart_frame(bounds: Bounds<Pixels>) -> Bounds<Pixels>
{
    Bounds::new(bounds.origin + point(px(12.), px(12.)), size(
        (bounds.size.width - px(24.)).max(px(1.)), (bounds.size.height - px(24.)).max(px(1.))))
}

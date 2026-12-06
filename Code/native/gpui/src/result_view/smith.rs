//! @brief 기록된 대각 S 채널과 정합 구동점의 Smith 궤적을 표시한다.

use gpui::{
    Bounds, ClickEvent, Context, Div, FocusHandle, Pixels, Point, Role, ScrollAnchor, ScrollHandle, Subscription, Window, canvas, div, fill,
    point, prelude::*, px, rgb, size,
};
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;
use tracewave_core::{PinnedResultQuery, Project};

use super::{action, action_with_focus, array, source_conditions, status, table};
use super::network::{impedance, sample_state, scalar};
use crate::workspace::{Workspace, control, scroll_focus, scroll_focus_if, stroke};

const PAGE_SIZE: usize = 64;
const MAX_EXTENT: f64 = 2.;

pub(super) struct SmithView
{
    page: Value,
    port: usize,
    admittance: bool,
    marker: usize,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
    chart_focus: FocusHandle,
    chart_anchor: ScrollAnchor,
    marker_focus: FocusHandle,
    marker_anchor: ScrollAnchor,
    previous_page: FocusHandle,
    next_page: FocusHandle,
    _scroll: [Subscription; 4],
    error: Option<String>,
}

impl SmithView
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let chart_focus = cx.focus_handle().tab_index(75).tab_stop(true);
        let marker_focus = cx.focus_handle().tab_index(82).tab_stop(true);
        let previous_page = cx.focus_handle().tab_index(78).tab_stop(true);
        let next_page = cx.focus_handle().tab_index(79).tab_stop(true);
        let chart_anchor = ScrollAnchor::for_handle(scroll.clone());
        let marker_anchor = ScrollAnchor::for_handle(scroll.clone());
        let subscriptions = [
            scroll_focus_if(&chart_focus, &chart_anchor, Window::last_input_was_keyboard, window, cx),
            scroll_focus(&marker_focus, &marker_anchor, window, cx),
            scroll_focus_if(&previous_page, &marker_anchor, Window::last_input_was_keyboard, window, cx),
            scroll_focus_if(&next_page, &marker_anchor, Window::last_input_was_keyboard, window, cx),
        ];
        Self {
            page: Value::Null,
            port: 0,
            admittance: false,
            marker: 0,
            bounds: Rc::default(),
            chart_focus,
            chart_anchor,
            marker_focus,
            marker_anchor,
            previous_page,
            next_page,
            _scroll: subscriptions,
            error: None,
        }
    }

    pub(super) fn reset(&mut self)
    {
        self.page = Value::Null;
        self.port = 0;
        self.marker = 0;
        self.bounds.set(None);
        self.error = None;
    }

    pub(super) fn open(&mut self, project: &Project, detail: &Value)
    {
        if detail["available_views"]["smith"] == true && self.page.is_null()
        {
            self.read(project, detail, 0);
        }
    }

    /// @brief 현재 포트와 기록 순서에서 공개 Smith 표본을 원본 고정값으로 읽는다.
    fn read(&mut self, project: &Project, detail: &Value, offset: usize)
    {
        let chart = if self.admittance { "admittance" } else { "impedance" };
        let query = PinnedResultQuery::Smith { port: self.port, chart, offset, limit: PAGE_SIZE };
        match project.read_pinned_result(&detail["source"], &detail["pin"], query)
        {
            Ok(response) =>
            {
                self.marker = self.marker.min(array(&response["points"]).len().saturating_sub(1));
                self.page = response;
                self.error = None;
            }
            Err(error) =>
            {
                self.page = Value::Null;
                self.error = Some(error.to_string());
            }
        }
    }

    pub(super) fn render(&self, detail: &Value, identity: Div, cx: &mut Context<Workspace>) -> Div
    {
        let panel = div().w_full().flex().flex_col().gap_2();
        if let Some(error) = &self.error
        {
            return panel.child(identity).child(div().id("smith-error").accessibility_id("smith-error")
                .role(Role::Alert).aria_label(error.clone()).child(error.clone()));
        }
        if detail["available_views"]["smith"] != true
        {
            return panel.child(identity).child(status("smith-unavailable", "Smith 차트에는 기록된 대각 S 채널이 필요합니다.".to_owned()));
        }
        let points = array(&self.page["points"]);
        let Some(sample) = points.get(self.marker) else
        {
            return panel.child(identity);
        };
        let mode = if self.admittance
        {
            "정규화 어드미턴스"
        }
        else
        {
            "정규화 임피던스"
        };
        let descriptor = &detail["descriptor"];
        let name = descriptor["port_names"][self.port].as_str().unwrap_or("포트 이름 미정");
        let plane = descriptor["reference_planes"][self.port].as_str().unwrap_or("미정");
        let ports = array(&descriptor["port_ids"]).len();
        let index = self.port + 1;
        let channel = format!("S{index}{index} · {name} · 기준면 {plane}");
        let offset = self.page["offset"].as_u64().unwrap_or_default() as usize;
        let total = self.page["total"].as_u64().unwrap_or_default();
        let count = points.len();
        let first = frequency(&points[0]);
        let last = frequency(&points[count - 1]);
        let controls = div().flex().flex_col().gap_2()
            .child(div().flex().flex_wrap().items_center().gap_2()
                .child(status("smith-channel", channel.clone()))
                .when(ports > 1, |line| line.child(
                    control("smith-port-next", "다음 포트", 76).on_click(action(cx, move |view, project| {
                        view.smith.port = (view.smith.port + 1) % ports;
                        view.smith.marker = 0;
                        view.smith.read(project, &view.detail, 0);
                    })),
                )))
            .child(div().flex().flex_wrap().items_center().gap_2()
                .child(status("smith-mode", mode.to_owned()))
                .child(control("smith-grid-mode", "임피던스 / 어드미턴스", 77).on_click(action(cx, move |view, project| {
                    view.smith.admittance = !view.smith.admittance;
                    view.smith.read(project, &view.detail, offset);
                }))));
        let title = format!("Smith 차트 · {channel} · {mode} · 표본 {}–{} / {total}", offset + 1, offset + count);
        let values: Vec<_> = points.iter().map(chart_point).collect();
        let chart = Chart::new(&values, self.admittance);
        let bounds = self.bounds.clone();
        let marker = self.marker;
        let plot = div().id("smith-chart").accessibility_id("smith-chart").role(Role::Image)
            .aria_label(title).track_focus(&self.chart_focus).w_full().h(px(270.))
            .bg(rgb(0xffffff)).border_1().border_color(rgb(0xd0d8e3))
            .focus(|style| style.border_color(rgb(0x125ca5)))
            .on_click(cx.listener(|workspace, event: &ClickEvent, _, cx| {
                if let ClickEvent::Mouse(event) = event
                {
                    workspace.update_results(|view, _| view.smith.pick(event.up.position));
                    cx.notify();
                }
            }))
            .child(canvas(move |bounds_value, _, _| bounds.set(Some(bounds_value)), move |bounds, _, window, _| {
                chart.paint(window, bounds, &values, marker);
            }).size_full());
        let reference = format!("포트 / Z0 {name} / {}", impedance(&sample["z0_ohm"]));
        panel.child(div().id("smith-chart-area").anchor_scroll(Some(self.chart_anchor.clone()))
            .flex().flex_col().gap_2().child(controls)
            .child(div().flex().flex_wrap().items_start().gap_3()
                .child(div().flex_1().min_w(px(310.)).flex().flex_col().gap_2()
                    .child(plot)
                    .child(status("smith-frequency-span", format!("{first:.9}–{last:.9} GHz · 표본 {}–{} / {total}",
                        offset + 1, offset + count))))
                .child(source_conditions("smith", detail, identity, reference))))
            .child(div().id("smith-marker-area").anchor_scroll(Some(self.marker_anchor.clone())).flex().flex_col().gap_2()
                .child(div().flex().flex_wrap().gap_2()
                .when(offset > 0, |line| line.child(
                    control("smith-page-prev", "이전 페이지", 78).track_focus(&self.previous_page)
                        .on_click(action_with_focus(cx, move |view, project| {
                            view.smith.marker = 0;
                            view.smith.read(project, &view.detail, offset.saturating_sub(PAGE_SIZE));
                            (view.smith.page["offset"] == 0).then(|| view.smith.next_page.clone())
                        })),
                ))
                .when_some(self.page["next_offset"].as_u64(), |line, next| line.child(
                    control("smith-page-next", "다음 페이지", 79).track_focus(&self.next_page)
                        .on_click(action_with_focus(cx, move |view, project| {
                            view.smith.marker = 0;
                            view.smith.read(project, &view.detail, next as usize);
                            view.smith.page["next_offset"].is_null().then(|| view.smith.previous_page.clone())
                        })),
                ))
                .when(count > 1, |line| line
                    .child(control("smith-sample-prev", "이전 기록", 80).on_click(action(cx, move |view, _| {
                        view.smith.marker = (view.smith.marker + count - 1) % count;
                    })))
                    .child(control("smith-sample-next", "다음 기록", 81).on_click(action(cx, move |view, _| {
                        view.smith.marker = (view.smith.marker + 1) % count;
                    })))))
                .child(div().id("smith-marker-focus").accessibility_id("smith-marker-focus").role(Role::Group)
                    .aria_label("Smith 선택 표본").track_focus(&self.marker_focus)
                    .child(marker_table(sample, self.admittance))))
    }

    fn pick(&mut self, cursor: Point<Pixels>)
    {
        if let Some(bounds) = self.bounds.get()
        {
            let points: Vec<_> = array(&self.page["points"]).iter().map(chart_point).collect();
            let chart = Chart::new(&points, self.admittance);
            let distance = |at| {
                let delta = chart.project(bounds, at) - cursor;
                f64::from(delta.x).hypot(f64::from(delta.y))
            };
            let nearest = points.iter().enumerate().filter_map(|(index, at)| at.map(|at| (index, distance(at))))
                .min_by(|(_, a), (_, b)| a.total_cmp(b));
            if let Some((index, gap)) = nearest
                && gap <= 16.
            {
                self.marker = index;
            }
        }
    }
}

fn marker_table(sample: &Value, admittance: bool) -> Div
{
    let (unit, title, physical, p_state, normalized, n_state) = if admittance
    {
        ("S", "구동점 어드미턴스", "input_admittance_siemens_ri", "admittance_state",
            "normalized_admittance_ri", "normalized_admittance_state")
    }
    else
    {
        ("Ω", "구동점 임피던스", "input_impedance_ohm_ri", "impedance_state",
            "normalized_impedance_ri", "normalized_impedance_state")
    };
    let region = match sample["passivity_region"].as_str()
    {
        Some("active_region") => "|Γ| > 1",
        Some("unit_circle") => "|Γ| = 1",
        Some("inside_unit_circle") => "|Γ| < 1",
        _ => "단위원 상태 미정",
    };
    let caption = format!("{region} · {}", sample_state(&sample["status"]));
    let origin = match sample["origin"].as_str()
    {
        Some("computed") => "계산 표본",
        Some("measured") => "측정 표본",
        Some("imported") => "가져온 표본",
        Some("interpolated") => "보간 표본",
        Some("derived") => "파생 표본",
        Some("synthetic") => "합성 표본",
        _ => "출처 미정",
    };
    let rows = [
        ("smith-marker-frequency", "주파수", format!("{:.9} GHz", frequency(sample))),
        ("smith-marker-reference", "기준 Z0", impedance(&sample["z0_ohm"])),
        ("smith-marker-gamma", "반사계수 Γ", complex(&sample["gamma_ri"], "무차원", &Value::Null)),
        ("smith-marker-normalized", "정규화 구동점", complex(&sample[normalized], "무차원", &sample[n_state])),
        ("smith-marker-physical", title, complex(&sample[physical], unit, &sample[p_state])),
        ("smith-marker-origin", "자료", origin.to_owned()),
    ].into_iter().map(|(id, label, value)| (id.to_owned(), vec![label.to_owned(), value])).collect();
    div().flex().flex_col().gap_2()
        .child(table("smith-marker-table", "Smith 기록 표본", &["항목", "선택 값"], rows))
        .child(status("smith-marker-state", caption))
        .when(sample["smith_valid"] == true && chart_point(sample).is_none(), |panel|
            panel.child(status("smith-marker-off-chart", "반사계수가 그림 범위 밖입니다.".to_owned())))
        .children(array(&sample["reasons"]).iter().enumerate().filter_map(|(index, explanation)| {
            let reason = match explanation.as_str()?
            {
                "wave_definition_unknown" => "기록의 파동 정의 미정",
                "phasor_convention_unknown" => "기록의 복소 위상 규약 미정",
                "port_mode_unsupported" => "기록 포트 모드 미지원",
                "current_orientation_unknown" => "포트 전류 방향 미정",
                "real_positive_z0_required" => "모든 포트에 양의 실수 기준 임피던스 필요",
                "masked_sample" => "해당 표본의 유효값 미기록",
                "nonfinite_projection" => "구동점 환산값이 숫자 범위를 초과했습니다.",
                _ => return None,
            };
            Some(status(format!("smith-reason-{index}"), reason.to_owned()))
        }))
        .child(status("smith-termination", "다른 포트는 기록된 기준 임피던스로 정합한 상태입니다.".to_owned()))
}

fn frequency(sample: &Value) -> f64
{
    sample["frequency_hz"].as_f64().unwrap_or_default() / 1e9
}

fn pair(value: &Value) -> Option<[f64; 2]>
{
    Some([value[0].as_f64()?, value[1].as_f64()?])
}

fn complex(value: &Value, unit: &str, state: &Value) -> String
{
    if let Some([real, imaginary]) = pair(value)
    {
        let sign = if imaginary.is_sign_negative() { "−" } else { "+" };
        return format!("{} {sign} {}j {unit}", scalar(real), scalar(imaginary.abs()));
    }
    match state.as_str()
    {
        Some("infinite") => "∞ · 극점".to_owned(),
        Some("nonfinite") => "표현 범위 초과".to_owned(),
        _ => "미정".to_owned(),
    }
}

fn chart_point(sample: &Value) -> Option<[f64; 2]>
{
    if sample["smith_valid"] != true
    {
        return None;
    }
    pair(&sample["gamma_ri"]).filter(|[real, imaginary]| real.hypot(*imaginary) <= MAX_EXTENT)
}

struct Chart
{
    extent: f64,
    admittance: bool,
}

impl Chart
{
    fn new(samples: &[Option<[f64; 2]>], admittance: bool) -> Self
    {
        let extent = samples.iter().flatten().map(|[r, i]| r.hypot(*i)).fold(1., f64::max);
        Self { extent, admittance }
    }

    fn project(&self, bounds: Bounds<Pixels>, [real, imaginary]: [f64; 2]) -> Point<Pixels>
    {
        let radius = (bounds.size.width.min(bounds.size.height) * 0.5 - px(12.)).max(px(1.)) / self.extent as f32;
        bounds.center() + point(radius * real as f32, radius * -imaginary as f32)
    }

    /// @brief 같은 반사계수 위에 임피던스 또는 부호를 회전한 어드미턴스 격자를 그린다.
    fn paint(&self, window: &mut Window, bounds: Bounds<Pixels>, samples: &[Option<[f64; 2]>], marker: usize)
    {
        let orientation = if self.admittance { -1. } else { 1. };
        let grid = |[real, imaginary]: [f64; 2]| self.project(bounds, [orientation * real, orientation * imaginary]);
        for resistance in [0., 0.2, 0.5, 1., 2., 5.]
        {
            let center = resistance / (1. + resistance);
            let radius = 1. / (1. + resistance);
            let circle = (0..=360).step_by(4).map(|degrees| {
                let (sin, cos) = f64::from(degrees).to_radians().sin_cos();
                grid([center + radius * cos, radius * sin])
            });
            let color = if resistance == 0. { 0x8599b2 } else { 0xccd9e8 };
            stroke(window, circle, px(1.), rgb(color).into());
        }
        for reactance in [-5., -2., -1., -0.5, -0.2, 0.2, 0.5, 1., 2., 5.]
        {
            let arc = (0..100).map(|point_index| {
                let step = f64::from(point_index) / 100.;
                let real = step / (1. - step);
                let denominator = (real + 1.).powi(2) + reactance * reactance;
                grid([(real * real + reactance * reactance - 1.) / denominator, 2. * reactance / denominator])
            }).chain([grid([1., 0.])]);
            stroke(window, arc, px(1.), rgb(0xccd9e8).into());
        }
        stroke(window, [grid([-1., 0.]), grid([1., 0.])].into_iter(), px(1.), rgb(0x8599b2).into());
        for adjacent in samples.windows(2)
        {
            if let [Some(a), Some(b)] = adjacent
            {
                stroke(window, [self.project(bounds, *a), self.project(bounds, *b)].into_iter(), px(2.), rgb(0x0866d8).into());
            }
        }
        if let Some(at) = samples[marker]
        {
            let center = self.project(bounds, at);
            window.paint_quad(fill(Bounds::new(center - point(px(4.), px(4.)), size(px(8.), px(8.))), rgb(0xffffff)));
            window.paint_quad(fill(Bounds::new(center - point(px(2.), px(2.)), size(px(4.), px(4.))), rgb(0x125ca5)));
        }
    }
}

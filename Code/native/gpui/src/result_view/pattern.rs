//! @brief 봉인한 방사의 2D 절단면과 3D 패턴을 같은 기록 표본으로 표시한다.

mod surface;

use gpui::{App, Bounds, Context, Div, FocusHandle, Pixels, Point, Role, ScrollAnchor, ScrollHandle, SharedString,
    Stateful, Subscription, TextAlign, TextRun, Window, canvas, div, fill, point, prelude::*, px, rgb, size};
use serde_json::Value;
use std::rc::Rc;
use tracewave_core::{Project, RadiationObservable, RadiationPattern, RadiationSample};

use super::{Tab, action, action_with_focus, status};
use crate::workspace::{Workspace, control, scroll_focus, scroll_focus_if, stroke};
use surface::SurfaceView;

const FLOOR_DB: f64 = -40.;
const SERIES: [(RadiationObservable, &str); 8] = [
    (RadiationObservable::Total, "총 전계"),
    (RadiationObservable::Theta, "Eθ"),
    (RadiationObservable::Phi, "Eφ"),
    (RadiationObservable::RightCircular, "RHCP"),
    (RadiationObservable::LeftCircular, "LHCP"),
    (RadiationObservable::Directivity, "지향성"),
    (RadiationObservable::Gain, "이득"),
    (RadiationObservable::RealizedGain, "실현 이득"),
];

pub(super) struct PatternView
{
    pattern: Option<Rc<RadiationPattern>>,
    observable: usize,
    decibels: bool,
    plane: usize,
    theta: usize,
    pub(super) show_surface: bool,
    surface: SurfaceView,
    mode_focus: [FocusHandle; 2],
    previous_theta: FocusHandle,
    next_theta: FocusHandle,
    chart_focus: FocusHandle,
    marker_focus: FocusHandle,
    chart_anchor: ScrollAnchor,
    marker_anchor: ScrollAnchor,
    _scroll: [Subscription; 4],
    error: Option<String>,
}

impl PatternView
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let chart_focus = cx.focus_handle().tab_index(53).tab_stop(true);
        let marker_focus = cx.focus_handle().tab_index(56).tab_stop(true);
        let previous_theta = cx.focus_handle().tab_index(54).tab_stop(true);
        let next_theta = cx.focus_handle().tab_index(55).tab_stop(true);
        let chart_anchor = ScrollAnchor::for_handle(scroll.clone());
        let marker_anchor = ScrollAnchor::for_handle(scroll.clone());
        let subscriptions = [
            scroll_focus_if(&chart_focus, &chart_anchor, Window::last_input_was_keyboard, window, cx),
            scroll_focus_if(&previous_theta, &marker_anchor, Window::last_input_was_keyboard, window, cx),
            scroll_focus_if(&next_theta, &marker_anchor, Window::last_input_was_keyboard, window, cx),
            scroll_focus(&marker_focus, &marker_anchor, window, cx),
        ];
        Self {
            pattern: None,
            observable: 0,
            decibels: false,
            plane: 0,
            theta: 0,
            show_surface: false,
            surface: SurfaceView::default(),
            mode_focus: [41, 42].map(|index| cx.focus_handle().tab_index(index).tab_stop(true)),
            previous_theta,
            next_theta,
            chart_focus,
            marker_focus,
            chart_anchor,
            marker_anchor,
            _scroll: subscriptions,
            error: None,
        }
    }

    pub(super) fn reset(&mut self)
    {
        self.pattern = None;
        self.plane = 0;
        self.theta = 0;
        self.error = None;
    }

    /// @brief 같은 실행의 직접 기록을 한 번 읽고 선택한 각도를 새 격자 범위에 맞춘다.
    pub(super) fn read(&mut self, project: &Project, detail: &Value, frequency: usize)
    {
        match project.read_pinned_radiation_pattern(&detail["source"], &detail["pin"], frequency, SERIES[self.observable].0)
        {
            Ok(pattern) =>
            {
                self.plane = self.plane.min(pattern.phi_deg.len().saturating_sub(1));
                self.theta = self.theta.min(pattern.theta_deg.len().saturating_sub(1));
                self.pattern = Some(Rc::new(pattern));
                self.error = None;
            }
            Err(error) =>
            {
                self.pattern = None;
                self.error = Some(error.to_string());
            }
        }
    }

    pub(super) fn render(&self, conditions: Stateful<Div>, cx: &mut Context<Workspace>) -> Div
    {
        let mode = self.show_surface;
        let mut panel = div().w_full().flex().flex_col().gap_2()
            .child(div().flex().gap_2()
                .child(control("radiation-mode-cut", "2D 절단면", 41).aria_selected(!mode)
                    .track_focus(&self.mode_focus[0]).when(!mode, |button| button.bg(rgb(0xe5eefc)))
                    .on_click(action_with_focus(cx, |view, _| {
                        view.pattern.show_surface = false;
                        Some(view.pattern.mode_focus[0].clone())
                    })))
                .child(control("radiation-mode-3d", "3D 패턴", 42).aria_selected(mode)
                    .track_focus(&self.mode_focus[1]).when(mode, |button| button.bg(rgb(0xe5eefc)))
                    .on_click(action_with_focus(cx, |view, _| {
                        view.pattern.show_surface = true;
                        Some(view.pattern.mode_focus[1].clone())
                    })))
                .child(control("radiation-mode-values", "편파 / 수치 표", 43)
                    .on_click(action_with_focus(cx, |view, project| {
                        let focus = view.radiation.select_direction(view.pattern.theta, view.pattern.plane);
                        view.tab = Tab::Polarization;
                        view.load_view(project);
                        Some(focus)
                    }))));
        if let Some(error) = &self.error
        {
            return panel.child(conditions).child(div().id("radiation-cut-error").accessibility_id("radiation-cut-error")
                .role(Role::Alert).aria_label(error.clone()).child(error.clone()));
        }
        let Some(pattern) = &self.pattern else
        {
            return panel.child(conditions).child(status("radiation-cut-state", "방사 패턴 미기록".to_owned()));
        };
        let phi = pattern.phi_deg[self.plane];
        let theta = pattern.theta_deg[self.theta];
        let comparison = angle_index(pattern, phi + 90.);
        let phi_count = pattern.phi_deg.len();
        let theta_count = pattern.theta_deg.len();
        let name = SERIES[self.observable].1;
        let scale = if self.decibels
        {
            let ceiling = pattern.peak_dbi.unwrap_or(0.);
            let unit = if pattern.peak_dbi.is_some() { "dBi" } else { "dB" };
            format!("{:.2}~{ceiling:.2} {unit}", ceiling + FLOOR_DB)
        }
        else
        {
            "정규화 진폭 0~1".to_owned()
        };
        panel = panel.child(div().flex().flex_wrap().items_center().gap_2()
            .child(status("radiation-cut-mode", format!("{name} · {scale}")))
            .child(control("radiation-cut-observable", "다음 관측량", 44).on_click(action(cx, |view, project| {
                view.pattern.observable = (view.pattern.observable + 1) % SERIES.len();
                view.load_radiation(project);
            })))
            .child(control("radiation-cut-scale", "선형 / dB", 45).on_click(action(cx, |view, _| {
                view.pattern.decibels = !view.pattern.decibels;
            }))));
        let description = format!("방사 극좌표 · {name} · {scale} · 30도 눈금 · 선택 평면 φ {phi}도");
        let draw = pattern.clone();
        let selected = self.plane;
        let marker = self.theta;
        let decibels = self.decibels;
        let previous_phi = if mode { "이전 φ 표본" } else { "이전 평면" };
        let next_phi = if mode { "다음 φ 표본" } else { "다음 평면" };
        panel = panel.child(div().flex().flex_wrap().items_center().gap_2()
                .child(status("radiation-cut-selected-plane", format!("선택 φ {phi}°")).text_color(rgb(0x125ca5)))
                .when_some(comparison.filter(|_| !mode), |line, other| line.child(
                    status("radiation-cut-orthogonal-plane", format!("직교 φ {}°", pattern.phi_deg[other])).text_color(rgb(0x9a4819)),
                ))
                .when(phi_count > 1, |line| line
                    .child(control("radiation-cut-phi-prev", previous_phi, 46).on_click(action(cx, move |view, _| {
                        view.pattern.plane = (view.pattern.plane + phi_count - 1) % phi_count;
                    })))
                    .child(control("radiation-cut-phi-next", next_phi, 47).on_click(action(cx, move |view, _| {
                        view.pattern.plane = (view.pattern.plane + 1) % phi_count;
                    })))));
        panel = if mode
        {
            panel.child(div().id("radiation-pattern-figure-area").anchor_scroll(Some(self.chart_anchor.clone()))
                .flex().flex_wrap().items_start().gap_3()
                .child(div().flex_1().min_w(px(310.))
                    .child(self.surface.render(draw, [marker, selected], decibels, scale, &self.chart_focus, cx)))
                .child(conditions))
        }
        else
        {
            let chart = div().id("radiation-cut-chart").accessibility_id("radiation-cut-chart").role(Role::Image)
                .aria_label(description).track_focus(&self.chart_focus)
                .w_full().h(px(270.)).bg(rgb(0xffffff)).border_1().border_color(rgb(0xd0d8e3))
                .focus(|style| style.border_color(rgb(0x125ca5)))
                .child(canvas(|_, _, _| (), move |bounds, _, window, cx| {
                    paint_chart(window, cx, bounds, &draw, selected, comparison, marker, decibels);
                }).size_full());
            panel.child(div().id("radiation-pattern-figure-area").anchor_scroll(Some(self.chart_anchor.clone()))
                .flex().flex_wrap().items_start().gap_3()
                .child(div().flex_1().min_w(px(310.)).flex().flex_col().gap_2().child(chart)
                    .child(status("radiation-cut-axis", "위쪽 θ 0° · 오른쪽 90° · 아래쪽 180° · 왼쪽 반대 φ".to_owned())))
                .child(conditions))
        };
        let markers = div().id("radiation-cut-marker-area").accessibility_id("radiation-cut-marker-area")
            .role(Role::Group).aria_label("기록한 방사 방향의 각도와 값")
            .track_focus(&self.marker_focus).anchor_scroll(Some(self.marker_anchor.clone())).flex().flex_col().gap_2()
            .child(div().flex().flex_wrap().items_center().gap_2()
                .child(status("radiation-cut-marker", format!("기록 θ {theta}° · {} / {theta_count}", self.theta + 1)))
                .when(self.theta > 0, |line| line.child(
                    control("radiation-cut-theta-prev", "이전 θ 표본", 54).track_focus(&self.previous_theta)
                        .on_click(action_with_focus(cx, |view, _| {
                            view.pattern.theta = view.pattern.theta.saturating_sub(1);
                            (view.pattern.theta == 0).then(|| view.pattern.next_theta.clone())
                        })),
                ))
                .when(self.theta + 1 < theta_count, |line| line.child(
                    control("radiation-cut-theta-next", "다음 θ 표본", 55).track_focus(&self.next_theta)
                        .on_click(action_with_focus(cx, move |view, _| {
                            view.pattern.theta += 1;
                            (view.pattern.theta + 1 == theta_count).then(|| view.pattern.previous_theta.clone())
                        })),
                )))
            .child(status("radiation-cut-primary", sample_at(pattern, self.theta, self.plane)));
        let markers = markers.when(!mode, |markers| markers
            .child(status("radiation-cut-opposite", angle_index(pattern, phi + 180.).map_or_else(
                || "반대쪽 절단면 미기록".to_owned(), |other| sample_at(pattern, self.theta, other),
            )))
            .when_some(comparison, |panel, other| panel
                .child(status("radiation-cut-comparison", sample_at(pattern, self.theta, other)))
                .when_some(angle_index(pattern, phi + 270.), |panel, opposite| panel.child(
                    status("radiation-cut-comparison-opposite", sample_at(pattern, self.theta, opposite)),
                ))));
        panel.child(markers)
    }
}

fn angle_index(pattern: &RadiationPattern, degrees: f64) -> Option<usize>
{
    let angle = degrees.rem_euclid(360.);
    pattern.phi_deg.iter().position(|&phi| phi == angle)
}

fn sample_at(pattern: &RadiationPattern, theta: usize, phi: usize) -> String
{
    let angle = pattern.phi_deg[phi];
    let unit = if pattern.peak_dbi.is_some() { "dBi" } else { "dB" };
    let Some(sample) = pattern.sample(theta, phi) else
    {
        return format!("φ {angle}° · 미기록");
    };
    let decibels = sample.decibels.map_or_else(|| "−∞".to_owned(), |value| format!("{value:.8}"));
    format!("φ {angle}° · 진폭 {:.8} · {decibels} {unit}", sample.normalized_amplitude)
}

fn paint_chart(
    window: &mut Window, cx: &mut App, bounds: Bounds<Pixels>, pattern: &RadiationPattern,
    selected: usize, comparison: Option<usize>, marker: usize, decibels: bool,
)
{
    let center = bounds.center();
    let radius_px = (bounds.size.width.min(bounds.size.height) * 0.5 - px(26.)).max(px(1.));
    let at = |angle: f64, radius: f64| {
        let (sin, cos) = angle.to_radians().sin_cos();
        center + point(radius_px * (sin * radius) as f32, radius_px * (-cos * radius) as f32)
    };
    let grid = rgb(0xc3d1e2).into();
    for ring in [0.25, 0.5, 0.75, 1.]
    {
        stroke(window, (0..=360).step_by(4).map(|angle| at(f64::from(angle), ring)), px(1.), grid);
        let label = if decibels
        {
            let level = pattern.peak_dbi.unwrap_or(0.) + FLOOR_DB * (1. - ring);
            format!("{level:.1}")
        }
        else
        {
            format!("{ring:.2}")
        };
        paint_tick(window, cx, at(53., ring) - point(px(0.), px(7.)), label);
    }
    for angle in (0..360).step_by(30)
    {
        stroke(window, [center, at(f64::from(angle), 1.)].into_iter(), px(1.), grid);
        let outside = 1. + f64::from(px(14.) / radius_px);
        paint_tick(window, cx, at(f64::from(angle), outside), format!("{angle}°"));
    }
    for (phi, color) in comparison.map(|index| (index, rgb(0xb46417))).into_iter()
        .chain([(selected, rgb(0x0866d8))])
    {
        let opposite = angle_index(pattern, pattern.phi_deg[phi] + 180.);
        for (azimuth, sign) in [(Some(phi), 1.), (opposite, -1.)]
        {
            if let Some(index) = azimuth
            {
                let location = |row, angle| pattern.sample(row, index)
                    .map(|sample| at(sign * angle, radius(sample, pattern.peak_dbi, decibels)));
                stroke(window, pattern.theta_deg.iter().copied().enumerate()
                    .filter_map(|(row, angle)| location(row, angle)), px(2.), color.into());
                if let Some(dot) = location(marker, pattern.theta_deg[marker])
                {
                    window.paint_quad(fill(Bounds::new(dot - point(px(2.), px(2.)), size(px(4.), px(4.))), color));
                }
            }
        }
    }
}

fn paint_tick(window: &mut Window, cx: &mut App, center: Point<Pixels>, label: String)
{
    let run = TextRun { len:label.len(), font:window.text_style().font(), color:rgb(0x425970).into(),
        background_color:None, underline:None, strikethrough:None };
    let line = window.text_system().shape_line(SharedString::from(label), px(10.), &[run], None);
    let height = line.ascent + line.descent;
    let origin = center - point(line.width() / 2., height / 2.);
    let _ = line.paint(origin, height, TextAlign::Left, None, window, cx);
}

fn radius(sample: RadiationSample, peak_dbi: Option<f64>, decibels: bool) -> f64
{
    if decibels
    {
        let floor = peak_dbi.unwrap_or(0.) + FLOOR_DB;
        sample.decibels.map_or(0., |value| ((value - floor) / -FLOOR_DB).clamp(0., 1.))
    }
    else
    {
        sample.normalized_amplitude.clamp(0., 1.)
    }
}

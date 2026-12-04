//! @brief 봉인한 방사 방향의 두 직교 절단면을 극좌표에 그린다.

use gpui::{Bounds, Context, Div, FocusHandle, Pixels, Role, Window, canvas, div, fill, point, prelude::*, px, rgb, size};
use serde_json::Value;
use std::rc::Rc;
use tracewave_core::{Project, RadiationObservable, RadiationPattern, RadiationSample};

use super::{action, action_with_focus, status};
use crate::workspace::{Workspace, control, stroke};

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

pub(super) struct CutView
{
    pattern: Option<Rc<RadiationPattern>>,
    observable: usize,
    decibels: bool,
    plane: usize,
    theta: usize,
    previous_theta: FocusHandle,
    next_theta: FocusHandle,
    error: Option<String>,
}

impl CutView
{
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self {
            pattern: None,
            observable: 0,
            decibels: false,
            plane: 0,
            theta: 0,
            previous_theta: cx.focus_handle().tab_index(45).tab_stop(true),
            next_theta: cx.focus_handle().tab_index(46).tab_stop(true),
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

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = div().w_full().flex().flex_col().gap_2();
        if let Some(error) = &self.error
        {
            return panel.child(div().id("radiation-cut-error").accessibility_id("radiation-cut-error")
                .role(Role::Alert).aria_label(error.clone()).child(error.clone()));
        }
        let Some(pattern) = &self.pattern else
        {
            return panel.child(status("radiation-cut-state", "방사 절단면 미기록".to_owned()));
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
            .child(control("radiation-cut-observable", "다음 관측량", 41).on_click(action(cx, |view, project| {
                view.cut.observable = (view.cut.observable + 1) % SERIES.len();
                view.load_radiation(project);
            })))
            .child(control("radiation-cut-scale", "선형 / dB", 42).on_click(action(cx, |view, _| {
                view.cut.decibels = !view.cut.decibels;
            }))));
        let description = format!("방사 극좌표 · {name} · {scale} · 선택 평면 φ {phi}도");
        let draw = pattern.clone();
        let selected = self.plane;
        let marker = self.theta;
        let decibels = self.decibels;
        panel
            .child(div().flex().flex_wrap().items_center().gap_2()
                .child(div().text_color(rgb(0x125ca5)).child(format!("φ {phi}°")))
                .when_some(comparison, |line, other| line.child(
                    div().text_color(rgb(0x9a4819)).child(format!("φ {}°", pattern.phi_deg[other])),
                ))
                .when(phi_count > 1, |line| line
                    .child(control("radiation-cut-phi-prev", "이전 평면", 43).on_click(action(cx, move |view, _| {
                        view.cut.plane = (view.cut.plane + phi_count - 1) % phi_count;
                    })))
                    .child(control("radiation-cut-phi-next", "다음 평면", 44).on_click(action(cx, move |view, _| {
                        view.cut.plane = (view.cut.plane + 1) % phi_count;
                    })))))
            .child(div().id("radiation-cut-chart").accessibility_id("radiation-cut-chart")
                .role(Role::Image).aria_label(description)
                .w_full().h(px(260.)).bg(rgb(0xffffff)).border_1().border_color(rgb(0xd0d8e3))
                .child(canvas(|_, _, _| (), move |bounds, _, window, _| {
                    paint_chart(window, bounds, &draw, selected, comparison, marker, decibels);
                }).size_full()))
            .child(status("radiation-cut-axis", "위쪽 θ 0° · 오른쪽 90° · 아래쪽 180° · 왼쪽 반대 φ".to_owned()))
            .child(div().flex().flex_wrap().items_center().gap_2()
                .child(status("radiation-cut-marker", format!("기록 θ {theta}° · {} / {theta_count}", self.theta + 1)))
                .when(self.theta > 0, |line| line.child(
                    control("radiation-cut-theta-prev", "이전 θ 표본", 45).track_focus(&self.previous_theta)
                        .on_click(action_with_focus(cx, |view, _| {
                            view.cut.theta = view.cut.theta.saturating_sub(1);
                            (view.cut.theta == 0).then(|| view.cut.next_theta.clone())
                        })),
                ))
                .when(self.theta + 1 < theta_count, |line| line.child(
                    control("radiation-cut-theta-next", "다음 θ 표본", 46).track_focus(&self.next_theta)
                        .on_click(action_with_focus(cx, move |view, _| {
                            view.cut.theta += 1;
                            (view.cut.theta + 1 == theta_count).then(|| view.cut.previous_theta.clone())
                        })),
                )))
            .child(status("radiation-cut-primary", sample_at(pattern, self.theta, self.plane)))
            .child(status("radiation-cut-opposite", angle_index(pattern, phi + 180.).map_or_else(
                || "반대쪽 절단면 미기록".to_owned(), |other| sample_at(pattern, self.theta, other),
            )))
            .when_some(comparison, |panel, other| panel
                .child(status("radiation-cut-comparison", sample_at(pattern, self.theta, other)))
                .when_some(angle_index(pattern, phi + 270.), |panel, opposite| panel.child(
                    status("radiation-cut-comparison-opposite", sample_at(pattern, self.theta, opposite)),
                )))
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
    window: &mut Window, bounds: Bounds<Pixels>, pattern: &RadiationPattern,
    selected: usize, comparison: Option<usize>, marker: usize, decibels: bool,
)
{
    let center = bounds.center();
    let radius_px = (bounds.size.width.min(bounds.size.height) * 0.5 - px(12.)).max(px(1.));
    let at = |angle: f64, radius: f64| {
        let (sin, cos) = angle.to_radians().sin_cos();
        center + point(radius_px * (sin * radius) as f32, radius_px * (-cos * radius) as f32)
    };
    let grid = rgb(0xc3d1e2).into();
    for ring in [0.25, 0.5, 0.75, 1.]
    {
        stroke(window, (0..=360).step_by(4).map(|angle| at(f64::from(angle), ring)), px(1.), grid);
    }
    for angle in (0..360).step_by(30)
    {
        stroke(window, [center, at(f64::from(angle), 1.)].into_iter(), px(1.), grid);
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

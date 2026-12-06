//! @brief 기록 격자의 3D 방사 망을 정투영하고 선택한 각도에 표식을 그린다.

use gpui::{
    App, Bounds, Context, Div, FocusHandle, PathBuilder, Pixels, Point, Rgba, Role, Window, canvas, div, fill, point,
    prelude::*, px, rgb, size,
};
use std::rc::Rc;
use tracewave_core::RadiationPattern;

use super::{FLOOR_DB, action, paint_tick, radius, status};
use crate::workspace::{Workspace, control, stroke};

const COLORS: usize = 12;

#[derive(Clone, Copy)]
pub(super) struct SurfaceView
{
    yaw: f64,
    pitch: f64,
}

impl Default for SurfaceView
{
    fn default() -> Self
    {
        Self { yaw: 35., pitch: 24. }
    }
}

impl SurfaceView
{
    pub(super) fn render(
        self, pattern: Rc<RadiationPattern>, marker: [usize; 2], decibels: bool,
        scale: String, focus: &FocusHandle, cx: &mut Context<Workspace>,
    ) -> Div
    {
        let [theta, phi] = marker;
        let theta_deg = pattern.theta_deg[theta];
        let phi_deg = pattern.phi_deg[phi];
        let caption = format!("3D 방사 격자 · θ {}개 · φ {}개 · 선택 θ {theta_deg}°, φ {phi_deg}° · {scale}",
            pattern.theta_deg.len(), pattern.phi_deg.len());
        let (minimum, maximum) = if decibels
        {
            let peak = pattern.peak_dbi.unwrap_or(0.);
            let unit = if pattern.peak_dbi.is_some() { "dBi" } else { "dB" };
            (format!("{:.2} {unit}", peak + FLOOR_DB), format!("{peak:.2} {unit}"))
        }
        else
        {
            ("0".to_owned(), "1".to_owned())
        };
        let rotations = [
            ("radiation-surface-left", "왼쪽 회전", -15., 0.),
            ("radiation-surface-right", "오른쪽 회전", 15., 0.),
            ("radiation-surface-up", "위로 회전", 0., 15.),
            ("radiation-surface-down", "아래로 회전", 0., -15.),
        ];
        div().w_full().flex().flex_col().gap_2()
            .child(div().flex().flex_wrap().items_center().gap_2()
                .children(rotations.into_iter().enumerate().map(|(index, (id, text, yaw, pitch))| {
                    control(id, text, 48 + index as isize).on_click(action(cx, move |view, _| {
                        let camera = &mut view.pattern.surface;
                        camera.yaw = (camera.yaw + yaw).rem_euclid(360.);
                        camera.pitch = (camera.pitch + pitch).clamp(-90., 90.);
                    }))
                }))
                .child(control("radiation-surface-reset", "보기 초기화", 52).on_click(action(cx, |view, _| {
                    view.pattern.surface = Self::default();
                }))))
            .child(status("radiation-surface-camera", format!("정투영 · 회전 {:.0}° · 고도 {:.0}°", self.yaw, self.pitch)))
            .child(div().id("radiation-surface-chart").accessibility_id("radiation-surface-chart")
                .role(Role::Image).aria_label(caption).track_focus(focus).w_full().h(px(295.))
                .bg(rgb(0xffffff)).border_1().border_color(rgb(0xd0d8e3))
                .focus(|style| style.border_color(rgb(0x125ca5)))
                .child(canvas(|_, _, _| (), move |bounds, _, window, cx| {
                    self.paint(window, cx, bounds, &pattern, marker, decibels);
                }).size_full()))
            .child(status("radiation-surface-scale", format!("반경과 색 · {scale}")))
            .child(div().flex().items_center().gap_2()
                .child(status("radiation-surface-minimum", minimum))
                .child(div().flex().flex_1().h(px(8.)).children((0..COLORS).map(|index| div().flex_1().bg(color(index)))))
                .child(status("radiation-surface-maximum", maximum)))
            .child(status("radiation-surface-basis", "X 빨강 · Y 초록 · Z 파랑 · 점은 선택한 NF2FF 기록 방향".to_owned()))
    }

    /// @brief 표시 반경만 사용해 화면에 투영하며 격자 이음은 인접 기록 사이에 둔다.
    fn paint(
        self, window: &mut Window, cx: &mut App, bounds: Bounds<Pixels>,
        pattern: &RadiationPattern, marker: [usize; 2], decibels: bool,
    )
    {
        let axes = self.axes();
        let scale = (bounds.size.width.min(bounds.size.height) * 0.5 - px(18.)).max(px(1.));
        let center = bounds.center();
        let project = |[x, y, z]: [f64; 3]| {
            let dot = |[a, b, c]: [f64; 3]| (x*a + y*b + z*c) as f32;
            point(scale * dot(axes[0]), scale * dot(axes[1]))
        };
        let n_theta = pattern.theta_deg.len();
        let n_phi = pattern.phi_deg.len();
        let mut points = Vec::with_capacity(n_theta * n_phi);
        for (ti, &theta) in pattern.theta_deg.iter().enumerate()
        {
            let (sin_theta, cos_theta) = theta.to_radians().sin_cos();
            for (pi, &phi) in pattern.phi_deg.iter().enumerate()
            {
                let level = pattern.sample(ti, pi).map_or(0., |sample| radius(sample, pattern.peak_dbi, decibels));
                let (sin_phi, cos_phi) = phi.to_radians().sin_cos();
                let delta = project([level*sin_theta*cos_phi, level*sin_theta*sin_phi, level*cos_theta]);
                points.push((center + delta, level));
            }
        }
        let closes = closes_azimuth(&pattern.phi_deg);
        let mut groups: [PathBuilder; COLORS] = std::array::from_fn(|_| PathBuilder::stroke(px(1.)));
        for theta in 0..n_theta
        {
            for phi in 0..n_phi
            {
                let index = theta * n_phi + phi;
                if theta + 1 < n_theta
                {
                    segment(&mut groups, points[index], points[index + n_phi]);
                }
                if phi + 1 < n_phi
                {
                    segment(&mut groups, points[index], points[index + 1]);
                }
                else if closes
                {
                    segment(&mut groups, points[index], points[theta * n_phi]);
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
        let origin = point(bounds.left() + px(34.), bounds.bottom() - px(34.));
        for (axis, color, label) in [([1., 0., 0.], 0xab3026, "X"), ([0., 1., 0.], 0x197c45, "Y"), ([0., 0., 1.], 0x165cca, "Z")]
        {
            let delta = project(axis);
            stroke(window, [origin, origin + delta * 0.21].into_iter(), px(2.), rgb(color).into());
            paint_tick(window, cx, origin + delta * 0.31, label.to_owned());
        }
        let selected = points[marker[0] * n_phi + marker[1]].0;
        window.paint_quad(fill(Bounds::new(selected - point(px(4.), px(4.)), size(px(8.), px(8.))), rgb(0xffffff)));
        window.paint_quad(fill(Bounds::new(selected - point(px(2.), px(2.)), size(px(4.), px(4.))), rgb(0x1c2533)));
    }

    fn axes(self) -> [[f64; 3]; 2]
    {
        let (sin_yaw, cos_yaw) = self.yaw.to_radians().sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.to_radians().sin_cos();
        [[-sin_yaw, cos_yaw, 0.], [sin_pitch*cos_yaw, sin_pitch*sin_yaw, -cos_pitch]]
    }
}

fn closes_azimuth(phi: &[f64]) -> bool
{
    if phi.len() < 3
    {
        return false;
    }
    (360. + phi[0] - phi[phi.len() - 1] - (phi[1] - phi[0])).abs() < 1e-9
}

fn segment(groups: &mut [PathBuilder; COLORS], (start, low): (Point<Pixels>, f64), (end, high): (Point<Pixels>, f64))
{
    if start != end
    {
        let index = (((low + high) * 0.5) * (COLORS - 1) as f64).round() as usize;
        groups[index].move_to(start);
        groups[index].line_to(end);
    }
}

fn color(index: usize) -> Rgba
{
    let blend = index as u32;
    let steps = (COLORS - 1) as u32;
    let channel = |first, last| (first * (steps - blend) + last * blend) / steps;
    rgb(channel(40, 227) << 16 | channel(135, 101) << 8 | channel(158, 31))
}

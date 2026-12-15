//! @brief 원래 격자의 네 반평면을 독립적으로 확인하고 극좌표의 선과 표식을 그린다.

use super::{FLOOR_DB, ticks};
use crate::workspace::stroke;
use gpui::{App, Bounds, PathBuilder, Pixels, Point, SharedString, TextAlign, TextRun, Window, fill, point, px, rgb, size};
use tracewave_core::{RadiationPattern, RadiationSample};

/// @brief 극좌표 눈금과 표본을 그릴 때와 마우스로 찾을 때 같은 중심과 반경을 사용한다.
pub(super) struct PolarGrid
{
    center: Point<Pixels>,
    radius: Pixels,
}

impl PolarGrid
{
    /// @brief 도표 안에서 눈금 글자가 차지하는 여백을 제외한다.
    pub(super) fn new(bounds: Bounds<Pixels>) -> Self
    {
        let radius = (bounds.size.width.min(bounds.size.height) * 0.5 - px(26.)).max(px(1.));
        Self { center: bounds.center(), radius }
    }

    /// @brief 각도와 최외곽 반경의 눈금을 원 바깥 같은 거리에 정렬한다.
    pub(super) fn outside(&self, angle: f64) -> Point<Pixels>
    {
        self.at(angle, 1. + f64::from(px(14.) / self.radius))
    }

    /// @brief 위가 0도이고 반대 반평면은 음의 각도로 표시한다.
    pub(super) fn at(&self, angle: f64, radius: f64) -> Point<Pixels>
    {
        let (sin, cos) = angle.to_radians().sin_cos();
        self.center + point(self.radius * (sin * radius) as f32, self.radius * (-cos * radius) as f32)
    }
}

/// @brief 선택 방향과 직교 방향 각각의 양쪽을 저장된 φ 열에서 직접 읽는다.
pub(super) fn paint_chart(
    window: &mut Window, cx: &mut App, bounds: Bounds<Pixels>, pattern: &RadiationPattern,
    indices: [Option<usize>; 4], marker: usize, decibels: bool,
)
{
    let grid_frame = PolarGrid::new(bounds);
    let at = |angle, radius| grid_frame.at(angle, radius);
    let grid = rgb(0xc3d1e2).into();
    for ring in [0.25, 0.5, 0.75, 1.]
    {
        stroke(window, (0..=360).step_by(4).map(|angle| at(f64::from(angle), ring)), px(1.), grid);
    }
    for angle in (0..360).step_by(30)
    {
        stroke(window, [grid_frame.center, at(f64::from(angle), 1.)].into_iter(), px(1.), grid);
        paint_tick(window, cx, grid_frame.outside(f64::from(angle)), format!("{angle}°"));
    }
    let mut segments = Vec::with_capacity(4 * pattern.theta_deg.len());
    for (index, sign, orthogonal) in halves(indices)
    {
        let color = if orthogonal
        {
            rgb(0xb46417)
        }
        else
        {
            rgb(0x0866d8)
        };
        let mut path = PathBuilder::stroke(px(2.));
        if orthogonal
        {
            path = path.dash_array(&[px(6.), px(4.)]);
        }
        let mut previous = None;
        let mut dot = None;
        let mut points = Vec::new();
        for (row, &angle) in pattern.theta_deg.iter().enumerate()
        {
            let Some(sample) = pattern.sample(row, index) else
            {
                previous = None;
                continue;
            };
            let distance = radius(sample, pattern.peak_dbi, decibels);
            let location = at(sign * angle, distance);
            if distance > 0. && pattern.theta_deg.len() <= 37
            {
                points.push(location);
            }
            if let Some(start) = previous
            {
                path.line_to(location);
                segments.push((start, location));
            }
            else
            {
                path.move_to(location);
                segments.push((location, location));
            }
            previous = Some(location);
            if row == marker
            {
                dot = Some(location);
            }
        }
        if let Ok(path) = path.build()
        {
            window.paint_path(path, color);
        }
        for center in points
        {
            window.paint_quad(fill(Bounds::new(center - point(px(1.5), px(1.5)), size(px(3.), px(3.))), color));
        }
        if let Some(center) = dot
        {
            window.paint_quad(fill(Bounds::new(center - point(px(4.), px(4.)), size(px(8.), px(8.))), rgb(0xffffff)));
            window.paint_quad(fill(Bounds::new(center - point(px(3.), px(3.)), size(px(6.), px(6.))), color));
        }
    }
    for (ring, center) in ticks::positions(&grid_frame, &segments, decibels)
    {
        let label = if decibels
        {
            let level = pattern.peak_dbi.unwrap_or(0.) + FLOOR_DB * (1. - ring);
            format!("{level:.1}")
        }
        else
        {
            format!("{ring:.2}")
        };
        paint_tick(window, cx, center, label);
    }
}

/// @brief 직교 양의 방향이 없어도 직교 반대 방향은 왼쪽에 따로 그린다.
pub(super) fn halves(indices: [Option<usize>; 4]) -> impl Iterator<Item = (usize, f64, bool)>
{
    [1_usize, 3, 0, 2].into_iter().filter_map(move |position|
    {
        let sign = if position < 2
        {
            1.
        }
        else
        {
            -1.
        };
        indices[position].map(|column| (column, sign, position % 2 == 1))
    })
}

/// @brief 각도와 반경 눈금을 실제 표시 위치 가운데에 맞춘다.
pub(super) fn paint_tick(window: &mut Window, cx: &mut App, center: Point<Pixels>, label: String)
{
    let run = TextRun
    {
        len:label.len(), font:window.text_style().font(), color:rgb(0x425970).into(),
        background_color:None, underline:None, strikethrough:None,
    };
    let line = window.text_system().shape_line(SharedString::from(label), px(10.), &[run], None);
    let height = line.ascent + line.descent;
    let origin = center - point(line.width() / 2., height / 2.);
    let _ = line.paint(origin, height, TextAlign::Left, None, window, cx);
}

/// @brief 반경에만 표시 범위를 적용하고 선택 표의 원래 dB 수치는 유지한다.
pub(super) fn radius(sample: RadiationSample, peak_dbi: Option<f64>, decibels: bool) -> f64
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

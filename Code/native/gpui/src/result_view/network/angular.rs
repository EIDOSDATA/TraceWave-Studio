//! @brief 고정 실행 두 건의 방사 단면을 같은 θ와 dBi 축에 표시한다.

use super::{OverlayLine, Plot, axis_number, axis_ticks, chart_frame, overlays, status};
use crate::workspace::{FocusTarget, stroke};
use gpui::{Bounds, Div, Pixels, Stateful, Window, canvas, div, fill, point, prelude::*, px, rgb, size};
use std::cell::Cell;
use std::rc::Rc;

/// @brief 양쪽 표본이 같은 각도에 있을 때 기준선을 한 번만 그리고 각 실행의 실제 높이를 표시한다.
fn paint_cut(window: &mut Window, frame: Bounds<Pixels>, series: &[(usize, u32, Plot)], marker: usize)
{
    let axis = &series[0].2;
    Plot::grid(window, frame);
    let vertical = |window: &mut Window, theta, color|
    {
        let x = axis.project(frame, theta, 0.).x;
        stroke(window, [point(x, frame.top()), point(x, frame.bottom())].into_iter(), px(1.), rgb(color).into());
    };
    for theta in axis_ticks(axis.horizontal)
    {
        vertical(window, theta, 0xe3eaf3);
    }
    if let Some((theta, _)) = axis.points.get(marker)
    {
        vertical(window, *theta, 0x52657b);
    }
    for (number, color, plot) in series
    {
        let ink = rgb(*color);
        plot.trace(window, frame, ink.into(), |_, _| true, *number == 2);
        plot.dots(window, frame, ink.into());
        if let Some((theta, Some(value))) = plot.points.get(marker)
        {
            let center = plot.project(frame, *theta, *value);
            let radius = if *number == 1
            {
                px(5.)
            }
            else
            {
                px(3.)
            };
            let origin = center - point(radius, radius);
            window.paint_quad(fill(Bounds::new(origin, size(radius * 2., radius * 2.)), ink));
        }
    }
}

/// @brief 선택과 마우스 판정에 동일한 그리기 영역을 쓰며 모든 값이 음의 무한대여도 초점을 유지한다.
pub(in crate::result_view) fn angular_plot(
    chart: Stateful<Div>, lines: Vec<OverlayLine>, marker: usize,
    bounds: Rc<Cell<Option<Bounds<Pixels>>>>, focus: &FocusTarget,
) -> Div
{
    let Some(series) = overlays::plots(lines) else
    {
        bounds.set(None);
        return focus.track_section(chart.flex().items_center().justify_center().child(status(
            "installation-cut-empty", "그래프에 표시할 유한한 dBi 값이 없습니다. 표에서 각도별 값을 확인하세요.".to_owned(),
        )));
    };
    let ticks = axis_ticks(series[0].2.horizontal);
    let levels = axis_ticks(series[0].2.vertical);
    let chart = chart.child(canvas(move |area, _, _| bounds.set(Some(chart_frame(area))),
        move |area, _, window, _| paint_cut(window, chart_frame(area), &series, marker)).size_full());
    div().w_full().min_w_0().flex().flex_col().gap_1().text_color(rgb(0x20344c))
        .child(div().flex().gap_1()
            .child(div().w(px(72.)).flex_none().flex().flex_col().items_end().justify_between().py_2()
                .children(levels.into_iter().rev().enumerate().map(|(index, value)|
                {
                    status(format!("installation-cut-y-{index}"), axis_number(value)).text_xs().whitespace_nowrap()
                })))
            .child(div().flex_1().min_w_0().child(focus.track_section(chart))))
        .child(div().flex().gap_1()
            .child(div().w(px(72.)).flex_none().text_xs().child("↑ dBi   → θ"))
            .child(div().flex_1().min_w_0().px_2().flex()
                .when(ticks.len() > 1, |axis| axis.justify_between())
                .when(ticks.len() == 1, |axis| axis.justify_center())
                .children(ticks.into_iter().enumerate().map(|(index, value)|
                {
                    status(format!("installation-cut-x-{index}"), format!("{}°", axis_number(value)))
                        .text_xs().whitespace_nowrap()
                }))))
}

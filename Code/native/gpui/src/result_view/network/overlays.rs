//! @brief 종류가 같은 고정 원본의 크기 곡선을 각자의 실제 주파수에 그린다.

use super::{Plot, axis_number, axis_rems, axis_ticks, chart_frame, comparison_height, status, vertical_ticks};
use gpui::{Bounds, Div, FocusHandle, Pixels, Role, canvas, div, prelude::*, px, rems, rgb};
use std::cell::Cell;
use std::rc::Rc;

/// @brief 실제 그린 영역과 두 끝의 주파수를 함께 전달해 단일 원본과 공통 축의 범위를 구분한다.
pub(in crate::result_view) struct OverlayMarker
{
    pub(in crate::result_view) viewport: Pixels,
    pub(in crate::result_view) focus: FocusHandle,
    pub(in crate::result_view) selected: Option<(usize, usize)>,
    pub(in crate::result_view) caption: String,
    pub(in crate::result_view) hint: String,
    pub(in crate::result_view) frame: Rc<Cell<Option<(Bounds<Pixels>, [f64; 2])>>>,
}

/// @brief 목록에서 부여한 번호와 색은 다른 자료를 숨겨도 유지한다.
pub(in crate::result_view) struct OverlayLine
{
    pub(in crate::result_view) number: usize,
    pub(in crate::result_view) color: u32,
    pub(in crate::result_view) points: Vec<(f64, Option<f64>)>,
}

impl OverlayLine
{
    /// @brief 단위별 표시 개수를 셀 때 누락 표본을 0으로 세지 않는다.
    fn label(&self) -> String
    {
        let style = if self.number % 2 == 0
        {
            "파선"
        }
        else
        {
            "실선"
        };
        let count = self.points.iter().filter_map(|(_, value)| *value).filter(|v| v.is_finite()).count();
        format!("{}번 {style} · {count}점", self.number)
    }
}

/// @brief 한 점인 경우에도 원본 위치를 유지하며 빈 범위에 가상의 관측점을 만들지 않는다.
fn extent(values: impl Iterator<Item = f64>) -> Option<[f64; 2]>
{
    let mut valid = values.filter(|value| value.is_finite());
    let first = valid.next()?;
    Some(valid.fold([first, first], |[low, high], value| [low.min(value), high.max(value)]))
}

/// @brief 주파수별 결측 위치를 유지하고 표시 가능한 크기가 전혀 없을 때는 빈 상태를 반환한다.
pub(super) fn plots(lines: Vec<OverlayLine>) -> Option<Vec<(usize, u32, Plot)>>
{
    let horizontal = extent(lines.iter().flat_map(|line| line.points.iter().map(|point| point.0)))?;
    let [low, high] = extent(lines.iter().flat_map(|line| line.points.iter().filter_map(|point| point.1)))?;
    let margin = if low == high
    {
        (low.abs() * 0.04).max(0.01)
    }
    else
    {
        high * 0.08 - low * 0.08
    };
    let vertical = [(low - margin).max(f64::MIN), (high + margin).min(f64::MAX)];
    let mut result = Vec::new();
    for mut line in lines
    {
        if line.points.is_empty()
        {
            continue;
        }
        for (frequency, value) in &mut line.points
        {
            if !frequency.is_finite() || value.is_some_and(|v| !v.is_finite())
            {
                *value = None;
            }
        }
        let plot = Plot { points: line.points, horizontal, vertical };
        result.push((line.number, line.color, plot));
    }
    Some(result)
}

/// @brief 원본 목록 순으로 범례를 표시하고 선택한 선은 전달받은 그리기 순서대로 마지막에 덧그린다.
pub(in crate::result_view) fn overlay_plot(
    lines: Vec<OverlayLine>, kind: &'static str, unit: &'static str, marker: Option<OverlayMarker>,
) -> Div
{
    let id = format!("comparison-curves-{kind}");
    let mut labels = lines.iter().map(|line| (line.number, line.color, line.label())).collect::<Vec<_>>();
    labels.sort_by_key(|entry| entry.0);
    let legend = labels.iter().map(|entry| entry.2.as_str()).collect::<Vec<_>>().join(" · ");
    let height = marker.as_ref().map_or(px(205.), |marker| comparison_height(marker.viewport));
    let mut panel = div().w_full().min_w_0().flex().flex_col().gap_1()
        .when(height < px(205.), |panel| panel.gap_0())
        .child(div().flex().flex_wrap().items_center().gap_2()
            .child(status(format!("{id}-kind"), format!("{kind} 크기 ({unit})")))
            .children(labels.into_iter().map(|(number, color, label)|
            {
                div().flex().items_center().gap_1()
                    .child(div().w(px(10.)).h(px(4.)).bg(rgb(color)))
                    .child(status(format!("{id}-line-{number}"), label).text_xs())
            }))
            .when_some(marker.as_ref(), |row, marker|
            {
                row.child(status(format!("{id}-keys"), marker.hint.clone()).text_xs())
            }));
    let Some(series) = plots(lines) else
    {
        let message = "표시할 수 있는 유한한 크기 표본이 없습니다.";
        let empty = format!("{id}-empty");
        let Some(marker) = marker else
        {
            return panel.child(status(empty, message.to_owned()));
        };
        return panel.child(div().id(empty.clone()).accessibility_id(empty).role(Role::Status)
            .track_focus(&marker.focus).aria_label(format!("{message} · {}", marker.caption))
            .border_1().border_color(rgb(0xd0d8e3)).focus(|style| style.border_color(rgb(0x125ca5)))
            .text_sm().text_color(rgb(0x425970)).child(message));
    };
    let horizontal = series[0].2.horizontal;
    let vertical = series[0].2.vertical;
    let [first, last] = horizontal.map(|value| value / 1e9);
    let range = format!("주파수 {first:.9}–{last:.9} GHz · 크기 {unit}");
    let mut caption = format!("{kind} 독립 곡선 · {legend} · {range} · 원본 {}–{} Hz", horizontal[0], horizontal[1]);
    let selected = marker.as_ref().and_then(|marker| marker.selected);
    let chart = div().id(id.clone()).accessibility_id(id.clone()).role(Role::Image)
        .w_full().h(height).bg(rgb(0xffffff)).border_1().border_color(rgb(0xd0d8e3))
        .when_some(marker.as_ref(), |chart, marker|
        {
            caption.push_str(&format!(" · {}", marker.caption));
            chart.track_focus(&marker.focus).cursor_pointer().focus(|style| style.border_color(rgb(0x125ca5)))
        })
        .aria_label(caption)
        .child(canvas(move |bounds, _, _|
        {
            if let Some(marker) = &marker
            {
                marker.frame.set(Some((chart_frame(bounds), horizontal)));
            }
        }, move |bounds, _, window, _|
        {
            let bounds = chart_frame(bounds);
            Plot::grid(window, bounds);
            for (number, color, plot) in &series
            {
                plot.trace(window, bounds, rgb(*color).into(), |_, _| true, number % 2 == 0);
                plot.dots(window, bounds, rgb(*color).into());
            }
            if let Some((number, index)) = selected
                && let Some((_, _, plot)) = series.iter().find(|line| line.0 == number)
                && let Some(&(hz, value)) = plot.points.get(index)
            {
                plot.paint_marker(window, bounds, hz, value, rgb(0x654698).into());
            }
        }).size_full());
    let ticks = axis_ticks(horizontal);
    let vertical = vertical_ticks(vertical, height);
    let axis_width = axis_rems(&vertical);
    panel = panel.child(div().flex().gap_1()
        .child(div().w(rems(axis_width)).flex_none().flex().flex_col().justify_between().py_2()
            .children(vertical.into_iter().rev().enumerate().map(|(index, value)|
            {
                status(format!("{id}-y-{index}"), axis_number(value)).text_xs().whitespace_nowrap()
            })))
        .child(div().flex_1().min_w_0().child(chart)));
    panel.child(div().ml(rems(axis_width + 0.25)).px_2().flex()
        .when(ticks.len() > 1, |axis| axis.justify_between())
        .when(ticks.len() == 1, |axis| axis.justify_center())
        .children(ticks.into_iter().enumerate().map(|(index, value)|
        {
            status(format!("{id}-x-{index}"), axis_number(value / 1e9)).text_xs().whitespace_nowrap()
        })))
        .child(status(format!("{id}-range"), range))
}

#[cfg(test)]
mod tests
{
    use super::{OverlayLine, plots};

    /// @brief 원본에 없는 주파수를 채우지 않고 첫째 선과 둘째 선의 서로 다른 주파수 축을 보존한다.
    #[test]
    fn independent_grids_keep_their_gaps_and_paint_order()
    {
        let first = OverlayLine { number: 8, color: 0, points: vec![(2., Some(-9.)), (4., None), (5., Some(-8.))] };
        let last = OverlayLine { number: 1, color: 1, points: vec![(3., Some(-6.)), (7., Some(-7.))] };
        assert_eq!(first.label(), "8번 파선 · 2점");
        assert_eq!(last.label(), "1번 실선 · 2점");
        let lines = plots(vec![first, last]).unwrap();
        assert_eq!(lines[0].0, 8);
        assert_eq!(lines[1].0, 1);
        assert_eq!(lines[0].2.horizontal, [2., 7.]);
        assert_eq!(lines[0].2.horizontal, lines[1].2.horizontal);
        assert_eq!(lines[0].2.vertical, lines[1].2.vertical);
        assert!(lines[0].2.vertical[1] < 0.);
        assert_eq!(lines[0].2.points[1], (4., None));
        assert_eq!(lines[1].2.points, [(3., Some(-6.)), (7., Some(-7.))]);
    }

    /// @brief 모두 미정인 자료와 한 점만 유효한 극단값을 구별하고 축 경계를 유한하게 유지한다.
    #[test]
    fn empty_and_single_frequency_traces_have_distinct_states()
    {
        let line = |points| OverlayLine { number: 1, color: 0, points };
        assert!(plots(Vec::new()).is_none());
        assert!(plots(vec![line(vec![(1., None), (2., Some(f64::NAN))])]).is_none());
        let series = plots(vec![line(Vec::new()), line(vec![(1., Some(f64::MAX))])]).unwrap();
        assert_eq!(series.len(), 1);
        assert_eq!(series[0].2.horizontal, [1., 1.]);
        assert!(series[0].2.vertical.into_iter().all(f64::is_finite));
        assert!(series[0].2.vertical[0] < series[0].2.vertical[1]);
    }
}

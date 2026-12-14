//! @brief 같은 극각의 실제 두 표본과 단면 최대, 전체 격자 최대를 구분한다.

use super::{Cuts, METRICS, PLANES, Section, Workspace};
use crate::result_view::{ResultView, Tab, network, status, table_with_spans};
use gpui::{ClickEvent, Context, Div, FocusHandle, KeyDownEvent, Pixels, Role, div, prelude::*, px, rgb};
use tracewave_core::RadiationPattern;
use uuid::Uuid;

/// @brief 마우스의 가로 위치에서 가장 가까운 기록을 고른다. 표본 간격은 일정하지 않을 수 있다.
fn nearest(theta: &[f64], fraction: f64) -> Option<usize>
{
    let first = *theta.first()?;
    let last = *theta.last()?;
    let target = first + (last - first) * fraction.clamp(0., 1.);
    theta.iter().enumerate().min_by(|(_, a), (_, b)|
        (*a - target).abs().total_cmp(&(*b - target).abs())).map(|(index, _)| index)
}

enum Selection<'a>
{
    Key(&'a str),
    Pointer(Pixels),
}

/// @brief 다른 주파수나 화면으로 전환한 뒤 이전 그래프에서 도착한 명령을 무시한다.
fn select(view: &mut ResultView, generation: Uuid, request: Selection<'_>) -> Option<FocusHandle>
{
    let comparison = &mut view.comparison;
    if view.tab != Tab::Compare || comparison.pages.generation != generation || comparison.has_draft()
        || comparison.installation.section != Section::Cuts
    {
        return None;
    }
    let cuts = &mut comparison.installation.cuts;
    let theta = &cuts.data.as_ref()?.as_ref().ok()?[0].theta_deg;
    cuts.marker = match request
    {
        Selection::Key(key) => network::marker_index(cuts.marker, theta.len(), key)?,
        Selection::Pointer(x) =>
        {
            let area = cuts.bounds.get()?;
            if area.size.width <= px(0.)
            {
                return None;
            }
            nearest(theta, f64::from(x - area.left()) / f64::from(area.size.width))?
        }
    };
    Some(cuts.chart.handle())
}

/// @brief 전력이 0인 기록은 음의 무한대로 표시하고 그림에서만 선을 끊는다.
fn db(value: Option<f64>) -> String
{
    value.map_or_else(|| "−∞".to_owned(), |db| format!("{db:.8}"))
}

impl Cuts
{
    /// @brief 선택점과 최댓값 표를 그래프와 같은 원본 열로 구성한다.
    pub(super) fn plot(&self, pair: &[RadiationPattern; 2], column: usize, generation: Uuid,
        cx: &mut Context<Workspace>) -> Div
    {
        let mut lines = Vec::new();
        let mut rows = Vec::new();
        let mut legend = div().flex().items_center().gap_2().flex_wrap();
        let theta = pair[0].theta_deg[self.marker];
        let title = format!("{} · {} · θ {theta}°", METRICS[self.metric].1, PLANES[self.plane].1);
        legend = legend.child(status("installation-cut-selection", title.clone()).text_color(rgb(0x20344c)));
        let mut caption = title;
        for (side, (label, color)) in [("A 실선", 0x1159ae), ("B 파선", 0xa2440d)].into_iter().enumerate()
        {
            let pattern = &pair[side];
            let points = pattern.theta_deg.iter().enumerate().map(|(index, angle)|
            {
                (*angle, pattern.sample(index, column).and_then(|sample| sample.decibels))
            }).collect::<Vec<_>>();
            let value = db(points[self.marker].1);
            let peak = db(points.iter().filter_map(|point| point.1).reduce(f64::max));
            caption.push_str(&format!(" · {label} {value} dBi"));
            legend = legend.child(status(format!("installation-cut-legend-{side}"), label.to_owned())
                .text_color(rgb(color)));
            rows.push((format!("installation-cut-side-{side}"),
                vec![label.to_owned(), value, peak, db(pattern.peak_dbi)]));
            lines.push(network::OverlayLine { number: side + 1, color, points });
        }
        let chart = div().id("installation-cut-chart").accessibility_id("installation-cut-chart")
            .role(Role::Image).aria_label(caption).w_full().h(px(180.)).bg(rgb(0xffffff))
            .border_1().border_color(rgb(0xd0d8e3)).focus(|style| style.border_color(rgb(0x125ca5)))
            .on_key_down(cx.listener(move |workspace, event: &KeyDownEvent, _, cx|
            {
                if !event.keystroke.modifiers.modified() && workspace.update_results(|view, _|
                    select(view, generation, Selection::Key(&event.keystroke.key))).flatten().is_some()
                {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |workspace, event: &ClickEvent, window, cx|
            {
                if let ClickEvent::Mouse(event) = event && let Some(focus) = workspace.update_results(|view, _|
                    select(view, generation, Selection::Pointer(event.up.position.x))).flatten()
                {
                    focus.focus(window, cx);
                    cx.notify();
                }
            }));
        div().flex().flex_col().w_full().min_w_0().gap_1()
            .child(legend)
            .child(network::angular_plot(chart, lines, self.marker, self.bounds.clone(), &self.chart))
            .child(table_with_spans("installation-cut-table", "방사 단면과 전체 격자의 최댓값 · 단위 dBi",
                &["실행", "선택 dBi", "단면 최대 dBi", "전체 최대 dBi"], &[2, 3, 3, 3], rows))
            .child(status("installation-cut-help",
                "클릭 또는 ← → 로 각도 선택 · Home 첫 각도 · End 마지막 각도".to_owned()).text_xs())
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 비등간격의 극각은 실제 가로 위치에서 선택하고 표본 사이 값을 만들지 않는다.
    #[test]
    fn selects_recorded_nonuniform_angles_and_keeps_nulls()
    {
        let theta = [5., 8., 105., 125.];
        assert_eq!(nearest(&theta, 0.49), Some(2));
        assert_eq!(nearest(&theta, -0.1), Some(0));
        assert_eq!(nearest(&theta, 1.1), Some(3));
        assert_eq!(nearest(&[], 0.4), None);
        assert_eq!(db(None), "−∞");
        assert_eq!(db(Some(-136.)), "-136.00000000");
    }
}

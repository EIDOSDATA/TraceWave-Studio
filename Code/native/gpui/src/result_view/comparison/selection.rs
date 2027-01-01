//! @brief 비교표와 그래프에서 같은 실제 주파수의 양쪽 출처와 복소 차이를 읽는다.

#[cfg(test)]
mod tests;

use super::{ComparisonView, Workspace, array, difference_text, origins, reason};
use crate::result_view::{ResultView, Tab, network::{ComparisonMarker, comparison_plot, marker_index}, status};
use gpui::{Bounds, ClickEvent, Context, Div, FocusHandle, KeyDownEvent, Pixels, Point, Stateful, div, prelude::*, rgb};
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;
use uuid::Uuid;

const KEYS: &str = "← → 표본 이동 · Home 첫 표본 · End 끝 표본";

/// @brief 로그 크기와 복소수 차이를 다른 물리량으로 표시한다.
fn outcome(page: &Value, row: &Value) -> String
{
    let pair = &row["difference_ri"];
    if !pair[0].is_number() || !pair[1].is_number()
    {
        return format!("차이 미평가 · {}", reason(row));
    }
    let unit = match (page["parameter_kind"].as_str(), page["unit"].as_str())
    {
        (Some("S"), _) => "선형",
        (_, Some("ohm")) => "Ω",
        (_, Some("S")) => "S",
        _ => "단위 미정",
    };
    format!("복소 차이 B−A ({unit}) · {}", difference_text(pair))
}

/// @brief 불균일한 격자에서도 포인터와 실제 가로 거리가 가장 짧은 표본을 찾는다.
fn nearest(rows: &[Value], bounds: Bounds<Pixels>, position: Point<Pixels>) -> Option<usize>
{
    if !bounds.contains(&position) || bounds.size.width <= gpui::px(0.)
    {
        return None;
    }
    let first = rows.first()?["frequency_hz"].as_f64()?;
    let last = rows.last()?["frequency_hz"].as_f64()?;
    let fraction = f64::from(position.x - bounds.left()) / f64::from(bounds.size.width);
    let frequency = first + (last - first) * fraction;
    rows.iter().enumerate().filter_map(|(index, row)|
    {
        Some((index, (row["frequency_hz"].as_f64()? - frequency).abs()))
    }).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(index, _)| index)
}

enum Target<'a>
{
    Key(&'a str),
    Point(Bounds<Pixels>, Point<Pixels>),
    Row(usize),
}

/// @brief 고정 자료나 조회가 바뀌면 이전 그래프와 표의 입력을 무시한다.
fn select(view: &mut ResultView, generation: Uuid, target: Target<'_>) -> Option<FocusHandle>
{
    let comparison = &mut view.comparison;
    if view.tab != Tab::Compare || comparison.pages.generation != generation || comparison.pages.conditions
        || comparison.has_draft() || !comparison.has_record()
    {
        return None;
    }
    let page = &mut comparison.pages;
    let rows = array(&page.page["points"]);
    page.marker = match target
    {
        Target::Key(key) => marker_index(page.marker, rows.len(), key)?,
        Target::Point(bounds, position) => nearest(rows, bounds, position)?,
        Target::Row(index) if index < rows.len() => index,
        Target::Row(_) => return None,
    };
    Some(comparison.sample_handle())
}

impl ComparisonView
{
    /// @brief 유한한 표시값이 전혀 없어도 범위 제목에서 각 표본의 사유를 읽을 수 있다.
    pub(super) fn sample_handle(&self) -> FocusHandle
    {
        if !self.pages.conditions && self.pages.trace.iter().any(|point| point.magnitude.iter().any(Option::is_some))
        {
            return self.chart.focus.clone();
        }
        self.range.handle()
    }

    /// @brief 쪽 단추와 보고서 입력에서 발생한 키는 표본을 옮기지 않는다.
    pub(super) fn sample_keys(&self, panel: Stateful<Div>, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let generation = self.pages.generation;
        let handle = self.sample_handle();
        panel.on_key_down(cx.listener(move |workspace, event: &KeyDownEvent, window, cx|
        {
            if !handle.is_focused(window) || event.keystroke.modifiers.modified()
            {
                return;
            }
            let target = Target::Key(&event.keystroke.key);
            if workspace.update_results(|view, _| select(view, generation, target)).flatten().is_some()
            {
                cx.stop_propagation();
                cx.notify();
            }
        }))
    }

    /// @brief 현재 쪽의 실수·허수 차이와 파생 여부를 선택한 표본과 함께 표시한다.
    pub(super) fn sample_plot(&self, rows: &[Value], unit: &str, cx: &mut Context<Workspace>) -> Div
    {
        let generation = self.pages.generation;
        let index = self.pages.marker;
        let mut frame = div().flex().flex_col().gap_1().min_w_0();
        let bounds = Rc::new(Cell::new(None));
        let mut marker = None;
        if let Some(row) = rows.get(index).filter(|_| self.has_record())
        {
            let frequency = row["frequency_hz"].as_f64().map_or_else(|| "주파수 미정".to_owned(),
                |hz| format!("{:.9} GHz", hz / 1e9));
            let label = format!("{frequency} · {}", origins(row).join(" · "));
            let result = outcome(&self.pages.page, row);
            marker = Some(ComparisonMarker
            {
                index,
                caption: format!("{label} · {result} · {KEYS}"),
                bounds: bounds.clone(),
            });
            frame = frame.child(div().flex().flex_col().px_2().py_1().border_l_2().border_color(rgb(0x654698)).bg(rgb(0xf2f5fa))
                .child(status("comparison-point-origins", label).text_color(rgb(0x183f6e)))
                .child(status("comparison-point-delta", result))
                .child(div().text_xs().text_color(rgb(0x465a70)).child(KEYS)));
        }
        let height = self.viewport.bounds().size.height;
        let plot = comparison_plot(&self.pages.trace, unit, &self.chart.focus, marker, height);
        let chart = div().id("comparison-chart-area").anchor_scroll(Some(self.chart.anchor.clone()))
            .w_full().min_w_0().flex().flex_col().gap_1()
            .when(self.has_record() && height < gpui::px(440.), |panel| panel.line_height(gpui::rems(17. / 16.)))
            .child(plot).when(self.has_record(), |panel| panel.child(frame))
            .when(self.has_record(), |chart| chart.on_click(cx.listener(move |workspace, event: &ClickEvent, window, cx|
            {
                if let ClickEvent::Mouse(event) = event && let Some(area) = bounds.get()
                {
                    let target = Target::Point(area, event.up.position);
                    if let Some(focus) = workspace.update_results(|view, _| select(view, generation, target)).flatten()
                    {
                        focus.focus(window, cx);
                        cx.notify();
                    }
                }
            })));
        div().min_w_0().child(chart)
    }

    /// @brief 표의 기존 열 순서와 접근성 이름을 유지하고 클릭하면 같은 주파수의 그래프로 돌아간다.
    pub(super) fn sample_cell(
        &self, cell: Stateful<Div>, row: usize, cx: &Context<Workspace>,
    ) -> Stateful<Div>
    {
        if !self.has_record()
        {
            return cell;
        }
        let generation = self.pages.generation;
        let cell = if row == self.pages.marker
        {
            cell.bg(rgb(0xdbeafb)).text_color(rgb(0x153f6e)).aria_selected(true)
        }
        else
        {
            cell.hover(|style| style.bg(rgb(0xeaf1fb)))
        };
        cell.cursor_pointer().on_click(cx.listener(move |workspace, _, window, cx|
        {
            if let Some(focus) = workspace.update_results(|view, _| select(view, generation, Target::Row(row))).flatten()
            {
                focus.focus(window, cx);
                cx.notify();
            }
        }))
    }
}

//! @brief 비교표의 쪽과 무관하게 고정한 한 곡선의 원본 표본을 선택한다.

use super::{Axis, ComparisonView, Curve, Library, OverlayLine};
use crate::result_view::{ResultView, Tab, network::{OverlayMarker, marker_index, overlay_plot}};
use crate::workspace::Workspace;
use gpui::{Bounds, Context, Div, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, Pixels, Point, div, prelude::*, px};
use std::cell::Cell;
use std::rc::Rc;
use uuid::Uuid;

pub(super) enum Input<'a>
{
    Key(&'a str),
    Point(Bounds<Pixels>, [f64; 2], Point<Pixels>),
}

impl Curve
{
    /// @brief 전체 표시 축에서 클릭한 가로 위치와 가장 가까운 원본 주파수를 찾는다. 동률이면 앞 표본을 쓴다.
    fn locate(&self, input: Input<'_>) -> Option<usize>
    {
        let (bounds, [low, high], position) = match input
        {
            Input::Key(key) => return marker_index(self.marker.unwrap_or(0), self.points.len(), key),
            Input::Point(bounds, range, position) => (bounds, range, position),
        };
        if !bounds.contains(&position) || bounds.size.width <= px(0.)
        {
            return None;
        }
        let part = f64::from(position.x - bounds.left()) / f64::from(bounds.size.width);
        let hz = low + (high - low) * part;
        if !hz.is_finite()
        {
            return None;
        }
        self.points.iter().enumerate().filter(|(_, point)| point.0.is_finite())
            .min_by(|(_, a), (_, b)| (a.0 - hz).abs().total_cmp(&(b.0 - hz).abs())).map(|(index, _)| index)
    }
}

impl Library
{
    /// @brief 앞서 표시한 대상이 그대로일 때만 원본 번호와 오른쪽 속성을 함께 전환한다.
    pub(super) fn mark(&mut self, axis: Axis, slot: usize, input: Input<'_>) -> Option<()>
    {
        if self.target(axis) != Some(slot)
        {
            return None;
        }
        let curve = self.slots[slot].as_mut()?;
        curve.marker = Some(curve.locate(input)?);
        self.selected = Some(slot);
        Some(())
    }
}

#[derive(Clone, Copy)]
struct Chart
{
    axis: Axis,
    slot: usize,
    page: Uuid,
    generation: Uuid,
}

impl Chart
{
    /// @brief 처음 생긴 표본 행이 도크에 가려지면 그래프와 함께 보이는 만큼만 이동한다.
    fn select(self, workspace: &mut Workspace, input: Input<'_>) -> Option<FocusHandle>
    {
        let scroll = workspace.scroll.clone();
        workspace.update_results(|view, _|
        {
            self.apply(view, input)?;
            let target = &view.comparison.curves.charts[self.axis as usize];
            target.reveal_after_layout(&scroll);
            Some(target.handle())
        }).flatten()
    }

    /// @brief 비교 조건이 바뀌거나 같은 번호를 다른 원본에 재사용하면 옛 입력을 버린다.
    fn apply(self, view: &mut ResultView, input: Input<'_>) -> Option<()>
    {
        let comparison = &mut view.comparison;
        if view.tab != Tab::Compare || comparison.has_draft() || comparison.pages.generation != self.page
            || comparison.curves.generation != self.generation
        {
            return None;
        }
        let curves = &mut comparison.curves;
        curves.library.mark(self.axis, self.slot, input)?;
        curves.inspecting = true;
        Some(())
    }
}

impl ComparisonView
{
    /// @brief 표본을 지닌 축마다 한 곳에만 초점을 주고 키와 포인터를 같은 선택 절차에 연결한다.
    pub(super) fn curve_chart(&self, axis: Axis, lines: Vec<OverlayLine>, cx: &mut Context<Workspace>) -> Div
    {
        let (kind, unit) = axis.labels();
        let library = &self.curves.library;
        let Some(slot) = library.target(axis) else
        {
            return overlay_plot(lines, kind, unit, None);
        };
        let chart = Chart { axis, slot, page: self.pages.generation, generation: self.curves.generation };
        let target = &self.curves.charts[axis as usize];
        let focus = target.handle();
        let frame = Rc::new(Cell::new(None));
        let readout = library.readout(axis);
        let hint = format!("{}번 곡선 · ← → 표본 이동 · Home · End", slot + 1);
        let caption = readout.as_ref().map_or_else(|| hint.clone(), |reading| format!("{} · {hint}", reading.caption()));
        let marker = OverlayMarker
        {
            viewport: self.viewport.bounds().size.height,
            focus: focus.clone(),
            selected: readout.as_ref().map(|reading| (slot + 1, reading.index)),
            caption,
            hint,
            frame: frame.clone(),
        };
        let panel = div().id(format!("comparison-curves-{kind}-area")).w_full().min_w_0().flex().flex_col().gap_1()
            .child(overlay_plot(lines, kind, unit, Some(marker)))
            .when_some(readout, |panel, reading| panel.child(reading.render(kind)))
            .on_key_down(cx.listener(move |workspace, event: &KeyDownEvent, window, cx|
            {
                if !focus.is_focused(window) || event.keystroke.modifiers.modified()
                {
                    return;
                }
                let input = Input::Key(&event.keystroke.key);
                if chart.select(workspace, input).is_some()
                {
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(move |workspace, event: &MouseDownEvent, window, cx|
            {
                if let Some((bounds, range)) = frame.get()
                {
                    let input = Input::Point(bounds, range, event.position);
                    if let Some(handle) = chart.select(workspace, input)
                    {
                        handle.focus(window, cx);
                        cx.notify();
                    }
                }
            }));
        target.track_input(panel)
    }
}

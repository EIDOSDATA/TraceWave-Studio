//! @brief 2D 방사 절단면에서 키보드와 마우스로 선택한 기록 방향을 편파 수치표와 공유한다.

use super::chart::{PolarGrid, paint_chart, radius};
use crate::result_view::{Tab, radiation::shifted};
use crate::workspace::Workspace;
use gpui::{Bounds, ClickEvent, Context, Div, FocusHandle, KeyDownEvent, MouseButton, Pixels, Point, Role,
    Stateful, canvas, div, prelude::*, px, rgb};
use std::cell::Cell;
use std::rc::Rc;
use tracewave_core::RadiationPattern;

pub(super) const GUIDE: &str = "기록점 클릭 · 좌우 φ · 상하 θ · Home 첫 평면 · End 마지막 평면";

/// @brief 곡선 사이를 보간하지 않고 기록된 네 반평면의 표본 중심에서 가장 가까운 점을 찾는다.
/// @param sample_radius 화면 표시 배율을 적용한 반경이다. 미기록이거나 중심에 겹친 표본은 고르지 않는다.
pub(super) fn pick(
    bounds: Bounds<Pixels>, cursor: Point<Pixels>, angles: &[f64], indices: [Option<usize>; 4],
    sample_radius: impl Fn(usize, usize) -> Option<f64>,
) -> Option<[usize; 2]>
{
    if !bounds.contains(&cursor)
    {
        return None;
    }
    let grid = PolarGrid::new(bounds);
    let mut nearest = None;
    let mut best = 6.;
    for side in [0, 2, 1, 3]
    {
        let Some(phi) = indices[side] else
        {
            continue;
        };
        let sign = if side < 2
        {
            1.
        }
        else
        {
            -1.
        };
        for (theta, &angle) in angles.iter().enumerate()
        {
            let Some(r) = sample_radius(theta, phi).filter(|radius| *radius > 0.) else
            {
                continue;
            };
            let delta = grid.at(sign * angle, r) - cursor;
            let distance = f64::from(delta.x).hypot(f64::from(delta.y));
            if distance < best
            {
                best = distance;
                nearest = Some([theta, phi]);
            }
        }
    }
    nearest
}

/// @brief 주파수나 관측량 변경 후에 도착한 이전 차트의 입력은 현재 방향을 바꾸지 않는다.
fn active(workspace: &Workspace, source: &Rc<RadiationPattern>, decibels: bool) -> bool
{
    workspace.visible_results().is_some_and(|(view, _)|
    {
        view.tab == Tab::Pattern && !view.pattern.show_surface && view.pattern.decibels == decibels
            && view.pattern.pattern.as_ref().is_some_and(|current| Rc::ptr_eq(current, source))
    })
}

/// @brief 차트에 초점이 있는 동안에만 표와 같은 방향키를 처리하고 일반 단축키는 전달한다.
pub(super) fn chart(
    pattern: Rc<RadiationPattern>, marker: [usize; 2], indices: [Option<usize>; 4], decibels: bool,
    description: String, focus: &FocusHandle, cx: &mut Context<Workspace>,
) -> Stateful<Div>
{
    let bounds = Rc::new(Cell::new(None));
    let painted = bounds.clone();
    let keys = pattern.clone();
    let source = pattern.clone();
    let target = focus.clone();
    div().id("radiation-cut-chart").accessibility_id("radiation-cut-chart").role(Role::Image)
        .aria_label(description).aria_description(GUIDE).track_focus(focus).w_full().h(px(350.))
        .bg(rgb(0xf8fafc)).border_1().border_color(rgb(0xd5deea)).focus(|style| style.border_color(rgb(0x1464ce)))
        .on_key_down(cx.listener(move |workspace, event: &KeyDownEvent, window, cx|
        {
            if event.keystroke.modifiers.modified() || !active(workspace, &keys, decibels)
            {
                return;
            }
            let moved = workspace.update_results(|view, _|
            {
                if !view.pattern.chart_focus.is_focused(window)
                {
                    return None;
                }
                let size = [keys.theta_deg.len(), keys.phi_deg.len()];
                let current = view.radiation.direction();
                let [theta, phi] = shifted(current, size, &event.keystroke.key)?;
                if [theta, phi] != current
                {
                    view.radiation.select_direction(theta, phi);
                }
                Some(())
            }).flatten();
            if moved.is_some()
            {
                cx.stop_propagation();
                cx.notify();
            }
        }))
        .on_click(cx.listener(move |workspace, event: &ClickEvent, window, cx|
        {
            let ClickEvent::Mouse(event) = event else
            {
                return;
            };
            let Some(area) = bounds.get() else
            {
                return;
            };
            if event.up.button != MouseButton::Left || !active(workspace, &source, decibels)
            {
                return;
            }
            let selected = pick(area, event.up.position, &source.theta_deg, indices, |theta, phi|
            {
                source.sample(theta, phi).map(|sample| radius(sample, source.peak_dbi, decibels))
            });
            if let Some([theta, phi]) = selected
            {
                workspace.update_results(|view, _|
                {
                    if view.radiation.direction() == marker
                    {
                        view.radiation.select_direction(theta, phi);
                    }
                });
            }
            target.focus(window, cx);
            cx.notify();
        }))
        .child(canvas(move |area, _, _| painted.set(Some(area)), move |area, _, window, cx|
        {
            paint_chart(window, cx, area, &pattern, indices, marker[0], decibels);
        }).size_full())
}

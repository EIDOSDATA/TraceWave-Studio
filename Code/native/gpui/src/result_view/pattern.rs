//! @brief 같은 봉인 결과의 관측 주파수와 각도 선택을 2D 절단면 및 3D 방사 패턴에서 공유한다.

mod chart;
mod interaction;
mod layout;
mod markers;
mod recovery;
mod surface;
mod ticks;
#[cfg(test)]
mod tests;

use gpui::{Context, Div, FocusHandle, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*, rgb};
use serde_json::Value;
use std::rc::Rc;
use uuid::Uuid;
use tracewave_core::{Project, RadiationObservable, RadiationPattern};

use super::{ResultView, array, power, source_conditions, status, workbench};
use crate::workspace::{FocusTarget, Workspace, scroll_focus_if};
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

/// @brief 표시 종류와 배율은 그래프에만 두고 방향은 편파 표의 단일 선택을 사용한다.
pub(super) struct PatternView
{
    pattern: Option<Rc<RadiationPattern>>,
    request: Uuid,
    observable: usize,
    decibels: bool,
    pub(super) show_surface: bool,
    surface: SurfaceView,
    mode_focus: [FocusTarget; 3],
    tool_focus: [FocusTarget; 4],
    previous_theta: FocusTarget,
    next_theta: FocusTarget,
    chart_focus: FocusHandle,
    marker_focus: FocusTarget,
    viewport: ScrollHandle,
    chart_anchor: ScrollAnchor,
    _scroll: Subscription,
    retry: FocusTarget,
    error: Option<Rc<str>>,
}

impl PatternView
{
    /// @brief 차트, 각도 조절 및 선택 표에 각각 키보드 탐색 지점을 만든다.
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let chart_focus = cx.focus_handle().tab_index(53).tab_stop(true);
        let chart_anchor = ScrollAnchor::for_handle(scroll.clone());
        let watch = scroll_focus_if(&chart_focus, &chart_anchor, Window::last_input_was_keyboard, window, cx);
        Self
        {
            pattern: None,
            request: Uuid::new_v4(),
            observable: 0,
            decibels: false,
            show_surface: false,
            surface: SurfaceView::new(window, cx),
            mode_focus: [41, 42, 43].map(|index| FocusTarget::new(index, window, cx)),
            tool_focus: [44, 45, 46, 47].map(|index| FocusTarget::new(index, window, cx)),
            previous_theta: FocusTarget::new(54, window, cx),
            next_theta: FocusTarget::new(55, window, cx),
            chart_focus,
            marker_focus: FocusTarget::new(56, window, cx),
            viewport: scroll.clone(),
            chart_anchor,
            _scroll: watch,
            retry: FocusTarget::new(41, window, cx),
            error: None,
        }
    }

    /// @brief 새로운 원본을 고르면 이전 격자와 오류를 제거한다.
    pub(super) fn reset(&mut self)
    {
        self.pattern = None;
        self.surface.reset();
        self.error = None;
    }

    /// @brief 공개 API가 원본 고정값을 대조하고 직접 기록에서 만든 표본만 표시한다.
    pub(super) fn read(&mut self, project: &Project, detail: &Value, frequency: usize)
    {
        self.request = Uuid::new_v4();
        match project.read_pinned_radiation_pattern(&detail["source"], &detail["pin"], frequency, SERIES[self.observable].0)
        {
            Ok(pattern) =>
            {
                self.pattern = Some(Rc::new(pattern));
                self.error = None;
            }
            Err(error) =>
            {
                self.pattern = None;
                self.error = Some(Rc::from(error.to_string()));
            }
        }
    }

    /// @brief 같은 관측량이나 주파수로 돌아와도 떠나기 전 차트의 명령을 받지 않는다.
    fn accepts(&self, tab: super::Tab, request: Uuid) -> bool
    {
        tab == super::Tab::Pattern && self.pattern.is_some() && self.request == request
    }

    /// @brief 결과를 고른 뒤 활성 보기에만 초점을 주고 미기록 원본에는 초점을 넘기지 않는다.
    pub(super) fn focus_handle(&self, view: &ResultView) -> Option<FocusHandle>
    {
        if let Some(retry) = self.retry_focus()
        {
            return Some(retry);
        }
        if self.pattern.is_none() || view.metrics["status"] == "unavailable"
            || !workbench::same_result(&view.detail, &view.metrics)
            || !array(&view.metrics["rows"]).get(view.frequency)?["frequency_hz"].is_number()
        {
            return None;
        }
        Some(self.mode_focus[usize::from(self.show_surface)].handle())
    }

    /// @brief 2D와 3D의 출처 및 기록 격자를 공통 속성 패널 한 곳에 표시한다.
    pub(super) fn properties(&self, view: &ResultView) -> Div
    {
        let scope = if self.show_surface
        {
            "surface"
        }
        else
        {
            "cut"
        };
        let panel = div().min_w_0().flex().flex_col().gap_2().child(
            source_conditions(scope, &view.detail, view.source_identity(), power::reference(&view.detail["descriptor"]))
                .w_full().border_0().bg(rgb(0xffffff)));
        let Some(pattern) = &self.pattern else
        {
            return panel;
        };
        if !workbench::same_result(&view.detail, &view.metrics) || view.metrics["status"] == "unavailable"
        {
            return panel;
        }
        panel.child(status("radiation-pattern-grid", format!("기록 격자 · θ {}개 · φ {}개",
            pattern.theta_deg.len(), pattern.phi_deg.len())).px_2())
            .child(status("radiation-pattern-source", "봉인한 NF2FF 표본을 사용합니다. 곡선 사이의 값은 기록으로 간주하지 않습니다.".to_owned())
                .mx_2().p_2().bg(rgb(0xf0f5fc)))
    }

    /// @brief 각도 열이 없는 경우 임의의 이웃 각도나 과거 화면을 대신 사용하지 않는다.
    pub(super) fn render(&self, view: &ResultView, cx: &mut Context<Workspace>) -> Div
    {
        let panel = div().w_full().min_w_0().flex().flex_col().gap_2().text_sm().text_color(rgb(0x20344c));
        if let Some(error) = &self.error
        {
            return panel.child(self.recovery(error, cx));
        }
        let Some(pattern) = &self.pattern else
        {
            return panel.child(status("radiation-cut-state", "방사 패턴 미기록".to_owned()));
        };
        let [theta, phi] = view.radiation.direction();
        let Some(indices) = pattern.cut_phi_indices(phi).filter(|_| theta < pattern.theta_deg.len()) else
        {
            return panel.child(status("radiation-cut-state", "선택한 각도는 현재 방사 격자에 없습니다.".to_owned()));
        };
        if !workbench::same_result(&view.detail, &view.metrics)
        {
            return panel.child(status("radiation-cut-state", "방사 자료의 원본과 입력 개정을 다시 확인하십시오.".to_owned()));
        }
        panel.child(self.modes(cx))
            .child(self.controls(pattern, phi, indices[1], cx).id(format!("radiation-planes-{}", self.request)))
            .child(self.figure(pattern, [theta, phi], indices, cx))
            .child(self.markers(pattern, theta, indices, cx).id(format!("radiation-markers-{}", self.request)))
    }
}

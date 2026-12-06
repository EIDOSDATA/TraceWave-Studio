//! @brief 같은 실행의 직접 각도 표본과 관측 목표를 표시한다.

use gpui::{Context, Div, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*, rgb};
use serde_json::{Value, json};
use tracewave_core::Project;

use super::{action, action_with_focus, array, status, table};
use crate::workspace::{Workspace, control, scroll_focus, section_title};

const PHI_PAGE_SIZE: usize = 5;

pub(super) struct RadiationView
{
    page: Value,
    theta: usize,
    phi_offset: usize,
    target: usize,
    error: Option<String>,
    previous_theta: FocusHandle,
    next_theta: FocusHandle,
    previous_phi: FocusHandle,
    next_phi: FocusHandle,
    table_focus: FocusHandle,
    table_anchor: ScrollAnchor,
    _table_scroll: Subscription,
}

impl RadiationView
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let table_focus = cx.focus_handle().tab_index(41).tab_stop(true);
        let table_anchor = ScrollAnchor::for_handle(scroll.clone());
        let subscription = scroll_focus(&table_focus, &table_anchor, window, cx);
        Self {
            page: Value::Null,
            theta: 0,
            phi_offset: 0,
            target: 0,
            error: None,
            previous_theta: cx.focus_handle().tab_index(35).tab_stop(true),
            next_theta: cx.focus_handle().tab_index(36).tab_stop(true),
            previous_phi: cx.focus_handle().tab_index(37).tab_stop(true),
            next_phi: cx.focus_handle().tab_index(38).tab_stop(true),
            table_focus,
            table_anchor,
            _table_scroll: subscription,
        }
    }

    pub(super) fn reset(&mut self)
    {
        self.page = Value::Null;
        self.theta = 0;
        self.phi_offset = 0;
        self.target = 0;
        self.error = None;
    }

    /// @brief 차트의 직접 θ와 φ를 포함하는 편파 표를 초기 선택한다.
    pub(super) fn select_direction(&mut self, theta: usize, phi: usize) -> FocusHandle
    {
        self.theta = theta;
        self.phi_offset = phi / PHI_PAGE_SIZE * PHI_PAGE_SIZE;
        self.table_focus.clone()
    }

    /// @brief 주파수와 직접 각도 행을 원본 고정 식별자로 다시 확인한다.
    pub(super) fn read(&mut self, project: &Project, detail: &Value, frequency: usize)
    {
        let mut query = json!({"frequency_index":frequency,"theta_offset":self.theta,"theta_limit":1});
        if let Some(target) = array(&detail["radiation_targets"]).get(self.target)
        {
            query["target_id"] = target["id"].clone();
        }
        match project.read_pinned_radiation(&detail["source"], &detail["pin"], &query)
        {
            Ok(page) =>
            {
                self.page = page;
                self.error = None;
            }
            Err(error) =>
            {
                self.page = Value::Null;
                self.error = Some(error.to_string());
            }
        }
    }

    pub(super) fn render(&self, detail: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = div().w_full().flex().flex_col().gap_2();
        if let Some(error) = &self.error
        {
            return panel.child(div().id("radiation-error").accessibility_id("radiation-error")
                .role(Role::Alert).aria_label(error.clone()).child(error.clone()));
        }
        let Some(theta) = self.page["theta_deg"][0].as_f64() else
        {
            return panel.child(status("radiation-state", "방사 표본 미기록".to_owned()));
        };
        let theta_count = self.page["theta_count"].as_u64().unwrap_or_default() as usize;
        let phi = array(&self.page["phi_deg"]);
        let phi_end = (self.phi_offset + PHI_PAGE_SIZE).min(phi.len());
        panel = panel.child(div().flex().flex_wrap().items_center().gap_2()
            .child(status("radiation-theta", format!("θ {theta}° · {} / {theta_count}", self.theta + 1)))
            .when(self.theta > 0, |line| line.child(
                control("radiation-theta-prev", "이전 θ", 35).track_focus(&self.previous_theta)
                    .on_click(action_with_focus(cx, |view, project| {
                        view.radiation.theta = view.radiation.theta.saturating_sub(1);
                        view.load_radiation(project);
                        (view.radiation.theta == 0).then(|| view.radiation.next_theta.clone())
                    })),
            ))
            .when_some(self.page["next_offset"].as_u64(), |line, next| line.child(
                control("radiation-theta-next", "다음 θ", 36).track_focus(&self.next_theta)
                    .on_click(action_with_focus(cx, move |view, project| {
                        view.radiation.theta = next as usize;
                        view.load_radiation(project);
                        view.radiation.page["next_offset"].is_null().then(|| view.radiation.previous_theta.clone())
                    })),
            )))
            .child(div().flex().flex_wrap().items_center().gap_2()
                .child(status("radiation-phi", format!("φ 표본 {}–{phi_end} / {}", self.phi_offset + 1, phi.len())))
                .when(self.phi_offset > 0, |line| line.child(
                    control("radiation-phi-prev", "이전 φ 묶음", 37).track_focus(&self.previous_phi)
                        .on_click(action_with_focus(cx, |view, _| {
                            let radiation = &mut view.radiation;
                            radiation.phi_offset = radiation.phi_offset.saturating_sub(PHI_PAGE_SIZE);
                            (radiation.phi_offset == 0).then(|| radiation.next_phi.clone())
                        })),
                ))
                .when(phi_end < phi.len(), |line| line.child(
                    control("radiation-phi-next", "다음 φ 묶음", 38).track_focus(&self.next_phi)
                        .on_click(action_with_focus(cx, |view, _| {
                            let radiation = &mut view.radiation;
                            radiation.phi_offset += PHI_PAGE_SIZE;
                            (radiation.phi_offset + PHI_PAGE_SIZE >= array(&radiation.page["phi_deg"]).len())
                                .then(|| radiation.previous_phi.clone())
                        })),
                )));
        let rows = (self.phi_offset..phi_end).map(|index| polarization_row(&self.page, index)).collect();
        div().child(div().id("radiation-sample-area").accessibility_id("radiation-sample-area").role(Role::Group)
            .aria_label("기록한 각도의 편파 수치").track_focus(&self.table_focus).anchor_scroll(Some(self.table_anchor.clone()))
            .child(panel.child(table("radiation-samples", "원거리장 편파 표",
                &["φ", "Eθ", "Eφ", "RHCP", "LHCP", "축비 / 상대 위상"], rows))
            .child(status("radiation-convention",
                "직접 NF2FF 표본 · 복소 전계 V·s/m · openEMS 원편파 규약 · 독립 물리 검증 미확립".to_owned()))
            .child(self.observation(array(&detail["radiation_targets"]).len(), cx))))
    }

    fn observation(&self, count: usize, cx: &mut Context<Workspace>) -> Div
    {
        let target = &self.page["target_observation"];
        let mut panel = div().flex().flex_col().gap_2().bg(rgb(0xf4f6f9)).p_2()
            .child(section_title("원래 관측 목표"));
        let Some(name) = target["name"].as_str() else
        {
            return panel.child(status("radiation-target", "계산 개정에 방사 관측 목표가 없습니다.".to_owned()));
        };
        panel = panel.child(div().flex().flex_wrap().items_center().gap_2()
            .child(status("radiation-target", format!("{name} · {} / {count}", self.target + 1)))
            .when(count > 1, |line| line
                .child(control("radiation-target-prev", "이전 목표", 39).on_click(action(cx, move |view, project| {
                    view.radiation.target = (view.radiation.target + count - 1) % count;
                    view.load_radiation(project);
                })))
                .child(control("radiation-target-next", "다음 목표", 40).on_click(action(cx, move |view, project| {
                    view.radiation.target = (view.radiation.target + 1) % count;
                    view.load_radiation(project);
                })))));
        let point = &target["observation"];
        let polarization = match point["polarization"].as_str()
        {
            Some("theta") => "Eθ",
            Some("phi") => "Eφ",
            Some("rhcp") => "RHCP",
            Some("lhcp") => "LHCP",
            Some("total") => "총 전계",
            _ => "편파 미정",
        };
        let target_freq = number(&point["frequency"]["value_si"], 1e9, "GHz");
        let theta = number(&point["theta_deg"], 1., "°");
        let phi = number(&point["phi_deg"], 1., "°");
        let gain = if target["value_state"] == "negative_infinity"
        {
            "−∞ dBi".to_owned()
        }
        else
        {
            number(&target["gain_dbi"], 1., "dBi")
        };
        let condition = match target["status"].as_str()
        {
            Some("conditional") => "조건부 충족",
            Some("fail") => "기준 미달",
            Some("recorded") => "기록",
            _ => "미평가",
        };
        panel
            .child(status("radiation-target-direction", format!("{target_freq} · θ {theta} · φ {phi} · {polarization}")))
            .child(status("radiation-target-gain", format!("실현 이득 {gain} · {condition}")))
            .when_some(point["minimum_gain_dbi"].as_f64(), |panel, minimum|
                panel.child(status("radiation-target-minimum", format!("기준 {minimum} dBi"))))
            .when_some(target["reason"].as_str(), |panel, reason|
                panel.child(status("radiation-target-reason", reason.to_owned())))
    }
}

fn polarization_row(page: &Value, index: usize) -> (String, Vec<String>)
{
    let polar = &page["polarization"][0][index];
    let axis = match polar["axial_ratio_state"].as_str()
    {
        Some("infinite_linear") => "∞ dB · 선편파".to_owned(),
        Some("undefined_zero_field") => "축비 미정".to_owned(),
        Some("overflow") => "축비 표현 범위 초과".to_owned(),
        _ => number(&polar["axial_ratio_db"], 1., "dB"),
    };
    let phase = number(&polar["relative_phase_deg"], 1., "°");
    (
        format!("radiation-phi-sample-{index}"),
        vec![
            number(&page["phi_deg"][index], 1., "°"),
            complex(&page["e_theta"][0][index]),
            complex(&page["e_phi"][0][index]),
            complex(&polar["rhcp_ri"]),
            complex(&polar["lhcp_ri"]),
            format!("{axis}\n{phase}"),
        ],
    )
}

fn number(value: &Value, divisor: f64, unit: &str) -> String
{
    value.as_f64().map_or_else(|| "미기록".to_owned(), |number| format!("{:.8} {unit}", number / divisor))
}

fn complex(value: &Value) -> String
{
    let (Some(real), Some(imaginary)) = (value[0].as_f64(), value[1].as_f64()) else
    {
        return "미기록".to_owned();
    };
    format!("{real:.6e}\n{imaginary:+.6e}j")
}

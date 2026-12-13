//! @brief 같은 실행의 직접 각도 표본과 관측 목표를 표시한다.

use gpui::{ClipboardItem, Context, Div, FocusHandle, Role, ScrollHandle, Stateful, Window, div, prelude::*, rgb};
use serde_json::{Value, json};
use tracewave_core::Project;

use super::{Tab, action, action_with_focus, array, export::ExportView, status, workbench::command};
use crate::workspace::{FocusTarget, Workspace, control, section_title};

mod samples;

const PHI_PAGE_SIZE: usize = 5;

pub(super) struct RadiationView
{
    page: Value,
    theta: usize,
    phi_offset: usize,
    selected_phi: usize,
    copied: bool,
    show_conditions: bool,
    target: usize,
    error: Option<String>,
    previous_theta: FocusHandle,
    next_theta: FocusHandle,
    previous_phi: FocusHandle,
    next_phi: FocusHandle,
    table_focus: FocusTarget,
    previous_sample: FocusTarget,
    next_sample: FocusTarget,
    return_cut: FocusTarget,
}

impl RadiationView
{
    /// @brief 표와 선택한 방향으로 돌아가는 각 단추의 초점 이동을 등록한다.
    pub(super) fn new(_scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            page: Value::Null,
            theta: 0,
            phi_offset: 0,
            selected_phi: 0,
            copied: false,
            show_conditions: false,
            target: 0,
            error: None,
            previous_theta: cx.focus_handle().tab_index(35).tab_stop(true),
            next_theta: cx.focus_handle().tab_index(36).tab_stop(true),
            previous_phi: cx.focus_handle().tab_index(37).tab_stop(true),
            next_phi: cx.focus_handle().tab_index(38).tab_stop(true),
            table_focus: FocusTarget::new(41, window, cx),
            previous_sample: FocusTarget::new(42, window, cx),
            next_sample: FocusTarget::new(43, window, cx),
            return_cut: FocusTarget::new(46, window, cx),
        }
    }

    pub(super) fn reset(&mut self)
    {
        self.page = Value::Null;
        self.theta = 0;
        self.phi_offset = 0;
        self.selected_phi = 0;
        self.copied = false;
        self.show_conditions = false;
        self.target = 0;
        self.error = None;
    }

    /// @brief 2D와 3D 차트에서 선택한 θ와 φ를 편파 표에도 같은 순번으로 유지한다.
    pub(super) fn select_direction(&mut self, theta: usize, phi: usize)
    {
        self.theta = theta;
        self.select_phi(phi);
    }

    /// @brief 편파 표에서 바꾼 방향을 같은 원본의 2D 및 3D 차트에서 읽는다.
    pub(super) fn direction(&self) -> [usize; 2]
    {
        [self.theta, self.selected_phi]
    }

    /// @brief 조회에 실패하거나 표본이 없는 경우 존재하지 않는 표로 초점을 보내지 않는다.
    pub(super) fn table_handle(&self) -> Option<FocusHandle>
    {
        if self.error.is_some() || !self.page["theta_deg"][0].is_number() || !self.page["phi_deg"][self.selected_phi].is_number()
        {
            return None;
        }
        Some(self.table_focus.handle())
    }

    /// @brief 현재 편파 표와 같은 직접 θ 위치를 돌려준다.
    pub(super) fn theta(&self) -> usize
    {
        self.theta
    }

    fn select_phi(&mut self, phi: usize)
    {
        self.selected_phi = phi;
        self.phi_offset = phi_page_start(phi);
        self.copied = false;
    }

    /// @brief 주파수와 직접 각도 행을 원본 고정 식별자로 다시 확인한다.
    pub(super) fn read(&mut self, project: &Project, detail: &Value, frequency: usize)
    {
        self.copied = false;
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

    pub(super) fn render(&self, detail: &Value, conditions: Stateful<Div>, export: &ExportView, cx: &mut Context<Workspace>) -> Div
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
        if phi_end == 0
        {
            return panel.child(status("radiation-state", "방사 표본 미기록".to_owned()));
        }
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
                            radiation.select_phi(radiation.phi_offset.saturating_sub(PHI_PAGE_SIZE));
                            (radiation.phi_offset == 0).then(|| radiation.next_phi.clone())
                        })),
                ))
                .when(phi_end < phi.len(), |line| line.child(
                    control("radiation-phi-next", "다음 φ 묶음", 38).track_focus(&self.next_phi)
                        .on_click(action_with_focus(cx, |view, _| {
                            let radiation = &mut view.radiation;
                            radiation.select_phi(radiation.phi_offset + PHI_PAGE_SIZE);
                            (radiation.phi_offset + PHI_PAGE_SIZE >= array(&radiation.page["phi_deg"]).len())
                                .then(|| radiation.previous_phi.clone())
                        })),
                )));
        let selection = self.table_focus.track(div().id("radiation-sample-area").accessibility_id("radiation-sample-area").role(Role::Group)
            .aria_label("기록한 각도의 편파 수치").border_1().border_color(rgb(0xffffff))
            .focus(|style| style.border_color(rgb(0x1464ce)))
            .child(panel.child(self.sample_controls(phi.len(), cx))));
        div().w_full().min_w_0().flex().flex_col().gap_2()
            .child(selection)
            .child(status("radiation-convention",
                "직접 NF2FF 표본 · 복소 전계 V·s/m · openEMS 원편파 규약 · 독립 물리 검증 미확립".to_owned()))
            .child(samples::render(&self.page, self.phi_offset..phi_end, self.selected_phi))
            .child(control("radiation-show-conditions",
                if self.show_conditions {"원본 조건 닫기"} else {"원본 조건 보기"}, 45)
                .aria_expanded(self.show_conditions)
                .on_click(action(cx, |view, _| view.radiation.show_conditions = !view.radiation.show_conditions)))
            .when(self.show_conditions, |panel| panel.child(conditions))
            .child(export.render_radiation(cx))
            .child(self.observation(array(&detail["radiation_targets"]).len(), cx))
    }

    /// @brief 방향별 복소 표본 하나를 원래 수치 정밀도의 JSON으로 복사한다.
    fn sample_controls(&self, count: usize, cx: &mut Context<Workspace>) -> Div
    {
        let index = self.selected_phi;
        let azimuth = number(&self.page["phi_deg"][index], 1., "°");
        div().flex().flex_wrap().items_center().gap_2()
            .child(status("radiation-selected-phi", format!("선택 φ {azimuth} · {} / {count}", index + 1)))
            .when(index > 0, |row|
            {
                let button = control("radiation-sample-prev", "이전 φ 표본", 42);
                row.child(self.previous_sample.track(command(button, cx, move |view, _|
                {
                    view.radiation.select_phi(index - 1);
                    (index == 1).then(|| view.radiation.next_sample.handle())
                })))
            })
            .when(index + 1 < count, |row|
            {
                let button = control("radiation-sample-next", "다음 φ 표본", 43);
                row.child(self.next_sample.track(command(button, cx, move |view, _|
                {
                    view.radiation.select_phi(index + 1);
                    (index + 2 == count).then(|| view.radiation.previous_sample.handle())
                })))
            })
            .child(control("radiation-copy-sample", "선택 표본 복사", 44)
                .on_click(cx.listener(|workspace, _, _, cx| {
                    let text = workspace.update_results(|view, _| {
                        let radiation = &mut view.radiation;
                        let index = radiation.selected_phi;
                        let page = &radiation.page;
                        radiation.copied = true;
                        json!({
                            "source":page["source"],"pin":page["pin"],"frequency_hz":page["frequency_hz"][view.frequency],
                            "theta_deg":page["theta_deg"][0],"phi_deg":page["phi_deg"][index],
                            "electric_field_unit":page["electric_field_unit"],"e_theta_ri":page["e_theta"][0][index],
                            "e_phi_ri":page["e_phi"][0][index],"polarization":page["polarization"][0][index],
                            "polarization_convention":page["polarization_convention"],"status":page["status"]
                        }).to_string()
                    });
                    if let Some(text) = text
                    {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                    cx.notify();
                })))
            .child(self.return_cut.track(command(control("radiation-return-cut", "선택 방향의 2D 절단면", 46), cx, |view, project|
            {
                view.tab = Tab::Pattern;
                view.pattern.show_surface = false;
                view.load_view(project);
                view.pattern.focus_handle(view)
            })))
            .when(self.copied, |row| row.child(div().id("radiation-copy-status").role(Role::Status)
                .aria_label("선택 표본을 복사했습니다.").child("선택 표본을 복사했습니다.")))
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

/// @brief 차트에서 선택한 φ가 편파 표의 처음 또는 끝 열에 있어도 그 표본이 속한 묶음을 연다.
fn phi_page_start(phi: usize) -> usize
{
    phi / PHI_PAGE_SIZE * PHI_PAGE_SIZE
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

#[cfg(test)]
mod tests
{
    use super::phi_page_start;

    /// @brief 두 방사 격자의 시작·경계·마지막 표본을 직접 포함하는 쪽을 선택한다.
    #[test]
    fn opens_the_page_containing_the_selected_azimuth()
    {
        for (phi, first) in [(0, 0), (4, 0), (5, 5), (11, 10), (71, 70)]
        {
            assert_eq!(phi_page_start(phi), first);
        }
    }
}

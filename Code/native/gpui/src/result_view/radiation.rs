//! @brief 같은 실행의 직접 각도 표본과 관측 목표를 표시한다.

use gpui::{Context, Div, FocusHandle, Pixels, Role, ScrollHandle, Window, div, prelude::*, px, rgb};
use serde_json::{Value, json};
use tracewave_core::Project;

use super::{ResultView, Tab, array, status};
use crate::workspace::{FocusTarget, Workspace, control, section_title};

mod actions;
mod controls;
mod properties;
mod samples;
mod selection;
mod visit;

pub(super) use selection::shifted;

#[cfg(test)]
mod tests;

const PHI_PAGE_SIZE: usize = 5;

pub(super) struct RadiationView
{
    page: Value,
    visit: visit::Visit,
    theta: usize,
    phi_offset: usize,
    selected_phi: usize,
    copied: bool,
    show_conditions: bool,
    target: usize,
    error: Option<String>,
    previous_theta: FocusTarget,
    next_theta: FocusTarget,
    previous_phi: FocusTarget,
    next_phi: FocusTarget,
    table_focus: FocusTarget,
    viewport: ScrollHandle,
    rows_scroll: ScrollHandle,
    previous_sample: FocusTarget,
    next_sample: FocusTarget,
    copy_focus: FocusTarget,
    conditions_focus: FocusTarget,
    return_cut: FocusTarget,
}

impl RadiationView
{
    /// @brief 표와 선택한 방향으로 돌아가는 각 단추의 초점 이동을 등록한다.
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            page: Value::Null,
            visit: visit::Visit::new(),
            theta: 0,
            phi_offset: 0,
            selected_phi: 0,
            copied: false,
            show_conditions: false,
            target: 0,
            error: None,
            previous_theta: FocusTarget::new(35, window, cx),
            next_theta: FocusTarget::new(36, window, cx),
            previous_phi: FocusTarget::new(37, window, cx),
            next_phi: FocusTarget::new(38, window, cx),
            table_focus: FocusTarget::new(44, window, cx),
            viewport: scroll.clone(),
            rows_scroll: ScrollHandle::new(),
            previous_sample: FocusTarget::new(45, window, cx),
            next_sample: FocusTarget::new(46, window, cx),
            copy_focus: FocusTarget::new(47, window, cx),
            conditions_focus: FocusTarget::new(48, window, cx),
            return_cut: FocusTarget::new(49, window, cx),
        }
    }

    /// @brief 편파의 주파수 이동과 방향 행이 같은 표시 회차에 속하도록 한다.
    pub(super) fn visit_id(&self) -> String
    {
        self.visit.id()
    }

    /// @brief 원본을 바꿀 때 방향·초점 안내와 복사 완료 표시를 지운다.
    pub(super) fn reset(&mut self)
    {
        self.page = Value::Null;
        self.visit = visit::Visit::new();
        self.theta = 0;
        self.phi_offset = 0;
        self.selected_phi = 0;
        self.rows_scroll.scroll_to_item(0);
        self.copied = false;
        self.show_conditions = false;
        self.target = 0;
        self.error = None;
    }

    /// @brief 2D와 3D 차트에서 선택한 θ와 φ를 편파 표에도 같은 순번으로 유지한다.
    pub(super) fn select_direction(&mut self, theta: usize, phi: usize)
    {
        let previous = self.direction();
        self.visit.select(previous, [theta, phi]);
        self.theta = theta;
        self.selected_phi = phi;
        self.reveal_row();
        self.copied = false;
    }

    /// @brief 표본 전환과 원본 조회 직후에만 현재 묶음 안의 행을 스크롤 대상으로 지정한다.
    fn reveal_row(&mut self)
    {
        let (offset, row) = phi_position(self.selected_phi);
        self.phi_offset = offset;
        self.rows_scroll.scroll_to_item(row);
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

    /// @brief 방위각 위치와 표에 표시할 묶음을 동시에 갱신한다.
    fn select_phi(&mut self, phi: usize)
    {
        self.select_direction(self.theta, phi);
    }

    /// @brief 주파수와 직접 각도 행을 원본 고정 식별자로 다시 확인한다.
    pub(super) fn read(&mut self, project: &Project, detail: &Value, frequency: usize)
    {
        self.visit = visit::Visit::new();
        self.copied = false;
        let mut query = json!({"frequency_index":frequency,"theta_offset":self.theta,"theta_limit":1});
        if let Some(target) = array(&detail["radiation_targets"]).get(self.target)
        {
            query["target_id"] = target["id"].clone();
        }
        match project.read_pinned_radiation(&detail["source"], &detail["pin"], &query)
        {
            Ok(page) if !selection::same_page(detail, &page, frequency, self.theta, self.selected_phi) =>
            {
                self.page = Value::Null;
                self.error = Some("기록한 원본, 입력 개정과 각도 격자가 현재 결과와 다릅니다.".to_owned());
            }
            Ok(page) =>
            {
                self.page = page;
                self.reveal_row();
                self.error = None;
            }
            Err(error) =>
            {
                self.page = Value::Null;
                self.error = Some(error.to_string());
            }
        }
    }

    /// @brief 표를 선택한 결과·주파수의 직접 격자와 대조한 뒤에만 선택과 내보내기를 제공한다.
    pub(super) fn render(&self, view: &ResultView, cx: &mut Context<Workspace>) -> Div
    {
        let panel = div().w_full().min_w_0().flex().flex_col().gap_2().child(view.pattern.mode_strip(true, cx));
        if let Some(error) = &self.error
        {
            return panel.child(div().id("radiation-error").accessibility_id("radiation-error")
                .role(Role::Alert).aria_label(error.clone()).child(error.clone()));
        }
        let Some(theta) = self.page["theta_deg"][0].as_f64() else
        {
            return panel.child(status("radiation-state", "방사 표본 미기록".to_owned()));
        };
        if !self.current(view)
        {
            return panel.child(status("radiation-state", "원본과 선택한 관측 주파수의 기록을 다시 확인하십시오.".to_owned()));
        }
        let rows = self.page["theta_count"].as_u64().unwrap_or_default() as usize;
        let columns = array(&self.page["phi_deg"]).len();
        let end = (self.phi_offset + PHI_PAGE_SIZE).min(columns);
        let state = selection::state(&self.page["polarization"][0][self.selected_phi]);
        let (axis, phase) = axis_and_phase(&self.page["polarization"][0][self.selected_phi]);
        let viewport = self.viewport.bounds().size.height;
        let height = compact_table_height(viewport);
        let fields = div().id("radiation-sample-area").track_focus(&self.table_focus.handle()).accessibility_id("radiation-sample-area")
            .role(Role::Group).aria_label("기록한 각도의 편파 수치")
            .aria_description("좌우 방위각 · 상하 극각 · Home과 End 처음과 끝 · Ctrl+C 표본 복사")
            .border_1().border_color(rgb(0xd5deea)).bg(rgb(0xf6f9fc)).px_2().w_full().min_w_0()
            .flex().flex_col().gap_1().focus(|style| style.border_color(rgb(0x1464ce)))
            .on_key_down(cx.listener(actions::key_down));
        let controls = div().flex().flex_col().gap_1()
            .child(self.controls(theta, rows, columns, end, height.is_some(), cx))
            .child(status("radiation-sample-state", state))
            .child(status("radiation-selected-polarization", format!("축비 {axis} · 상대 위상 {phase}")))
            .child(status("radiation-keys", "표에서 ← → φ · ↑ ↓ θ · Home 처음 · End 끝 · Ctrl+C 선택 표본 복사".to_owned()).text_xs());
        let table = samples::render(self, self.phi_offset..end, height.unwrap_or(px(400.)), cx);
        let group = if height.is_some()
        {
            // 각도와 표가 먼저 들어가야 한다. 이동 단추까지 함께 들어가면 같은 화면에 표시한다.
            let direction = div().flex().flex_wrap().items_center().gap_2()
                .child(self.theta_label(theta, rows)).child(self.phi_label(columns));
            let samples = div().flex().flex_col().gap_1()
                .child(fields.py(direction_padding(viewport)).child(direction)).child(table);
            self.table_focus.track_trailing_preview(div().flex().flex_col().gap_2().child(controls).child(samples))
        }
        else
        {
            self.table_focus.track_input(div().flex().flex_col().gap_2().child(fields.py_2().child(controls)).child(table))
        };
        let selection = div().id(self.visit.id()).w_full().min_w_0().flex().flex_col().gap_2()
            .child(group)
            .child(status("radiation-convention",
                "직접 NF2FF 표본 · 복소 전계 V·s·m⁻¹ · openEMS 원편파 규약 · 독립 물리 검증 미확립".to_owned())
                .p_2().bg(rgb(0xfff6e8)).text_color(rgb(0x865000)))
            .child(self.actions(cx))
            .when(self.show_conditions, |panel| panel.child(self.origin()))
            .child(view.export.render_radiation(view, self.theta, cx))
            .child(self.observation(array(&view.detail["radiation_targets"]).len(), cx));
        panel.child(selection)
    }

    /// @brief 계산 개정에서 정의한 관측 목표와 현재 표의 선택 방향을 구분한다.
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
            .child(status("radiation-target", format!("{name} · 목표 {}번 · 총 {count}개", self.target + 1)))
            .when(count > 1, |line|
            {
                line.child(self.visit.command(control("radiation-target-prev", "이전 목표", 39), cx, move |view, project|
                {
                    view.radiation.target = (view.radiation.target + count - 1) % count;
                    view.load_radiation(project);
                    view.radiation.table_handle()
                }))
                .child(self.visit.command(control("radiation-target-next", "다음 목표", 40), cx, move |view, project|
                {
                    view.radiation.target = (view.radiation.target + 1) % count;
                    view.load_radiation(project);
                    view.radiation.table_handle()
                }))
            }));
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

/// @brief 짧은 본문에서는 초점 여백과 각도 한 줄을 제외한 높이로 표를 제한하고 두 줄로 감긴 표본 한 행은 남긴다.
fn compact_table_height(viewport: Pixels) -> Option<Pixels>
{
    (viewport < px(700.)).then(|| (viewport - px(60.)).clamp(px(194.), px(400.)))
}

/// @brief 짧은 본문에서 키 안내의 아랫부분만 걸리지 않도록 남는 여백을 선택 각도의 위아래에 둔다.
fn direction_padding(viewport: Pixels) -> Pixels
{
    if viewport < px(300.) { px(6.) } else { px(0.) }
}

/// @brief 차트에서 선택한 φ가 편파 표의 처음 또는 끝 열에 있어도 그 표본이 속한 묶음을 연다.
fn phi_position(phi: usize) -> (usize, usize)
{
    let row = phi % PHI_PAGE_SIZE;
    (phi - row, row)
}

/// @brief 화면 표시에서 미정 축비와 선편파의 무한 축비를 구별한다.
fn axis_and_phase(polar: &Value) -> (String, String)
{
    let axis = match polar["axial_ratio_state"].as_str()
    {
        Some("infinite_linear") => "∞ dB · 선편파".to_owned(),
        Some("undefined_zero_field") => "미정".to_owned(),
        Some("overflow") => "표현 범위 초과".to_owned(),
        _ => number(&polar["axial_ratio_db"], 1., "dB"),
    };
    let phase = match polar["relative_phase_state"].as_str()
    {
        Some("undefined_zero_component") => "미정".to_owned(),
        _ => number(&polar["relative_phase_deg"], 1., "°"),
    };
    (axis, phase)
}

/// @brief 선택 요약과 같은 규칙으로 각 표본의 축비와 상대 위상을 읽는다.
fn polarization_row(page: &Value, index: usize) -> (String, Vec<String>)
{
    let polar = &page["polarization"][0][index];
    let (axis, phase) = axis_and_phase(polar);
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

/// @brief 직접 관측한 값만 단위와 함께 표시한다.
fn number(value: &Value, divisor: f64, unit: &str) -> String
{
    value.as_f64().map_or_else(|| "미기록".to_owned(), |number| format!("{:.8} {unit}", number / divisor))
}

/// @brief 원래 복소 성분을 실수부와 허수부로 구분한다.
fn complex(value: &Value) -> String
{
    let (Some(real), Some(imaginary)) = (value[0].as_f64(), value[1].as_f64()) else
    {
        return "미기록".to_owned();
    };
    format!("{real:.6e}\n{imaginary:+.6e}j")
}

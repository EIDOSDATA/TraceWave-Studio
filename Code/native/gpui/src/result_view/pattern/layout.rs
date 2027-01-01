//! @brief 방사 보기 전환과 관측량, 배율, 직접 기록한 φ 평면 선택을 구성한다.

use super::{FLOOR_DB, PatternView, SERIES, interaction};
use crate::result_view::{Tab, status, workbench::command};
use crate::workspace::{Workspace, control};
use gpui::{Context, Div, FontWeight, Pixels, Role, Size, Stateful, div, prelude::*, px, relative, rgb};
use std::rc::Rc;
use tracewave_core::RadiationPattern;

impl PatternView
{
    /// @brief 접근성 명령과 키보드로 전환할 때도 같은 주파수와 θ·φ를 유지한다.
    pub(super) fn modes(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        self.mode_strip(false, cx)
    }

    /// @brief 수치 표에서 출발해도 원래 관측 주파수와 방향을 기존 차트에 전달한다.
    pub(in crate::result_view) fn mode_strip(&self, values: bool, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let tabs = [("radiation-mode-cut", "2D 절단면"), ("radiation-mode-3d", "3D 패턴"), ("radiation-mode-values", "편파 수치표")];
        div().id("radiation-mode-tabs").accessibility_id("radiation-mode-tabs").role(Role::TabList).aria_label("방사 보기")
            .flex().flex_wrap().gap_1().bg(rgb(0xf4f7fb)).border_b_1().border_color(rgb(0xd5deea))
            .children(tabs.into_iter().enumerate().map(|(index, (id, title))|
            {
                let selected = if values
                {
                    index == 2
                }
                else
                {
                    index == usize::from(self.show_surface)
                };
                let button = control(id, title, 41 + index as isize).role(Role::Tab).aria_selected(selected)
                    .rounded(px(0.)).text_sm().border_b_2().border_color(rgb(0xd5deea)).bg(rgb(0xffffff))
                    .focus(|style| style.bg(rgb(0xe7f1ff)).border_color(rgb(0x20344c)))
                    .when(selected, |style| style.font_weight(FontWeight::SEMIBOLD).border_color(rgb(0x1464ce)).text_color(rgb(0x1157b3)));
                self.mode_focus[index].track(command(button, cx, move |view, project|
                {
                    if index == 2
                    {
                        view.tab = Tab::Polarization;
                        view.load_view(project);
                        return view.radiation.table_handle();
                    }
                    if view.pattern.show_surface != (index == 1)
                    {
                        view.pattern.request = uuid::Uuid::new_v4();
                        view.pattern.show_surface = index == 1;
                    }
                    if view.tab == Tab::Polarization
                    {
                        view.tab = Tab::Pattern;
                        view.load_view(project);
                        return view.pattern.focus_handle(view);
                    }
                    Some(view.pattern.mode_focus[index].handle())
                }))
            }))
    }

    /// @brief 직접 기록한 평면만 차례로 선택하며 역방향 관측이 없을 때도 원래 평면을 보존한다.
    pub(super) fn controls(
        &self, pattern: &Rc<RadiationPattern>, selected: usize, comparison: Option<usize>, cx: &mut Context<Workspace>,
    ) -> Div
    {
        let count = pattern.phi_deg.len();
        let (previous, next) = if self.show_surface
        {
            ("이전 φ 표본", "다음 φ 표본")
        }
        else
        {
            ("이전 평면", "다음 평면")
        };
        let name = SERIES[self.observable].1;
        let scale = if self.show_surface
        {
            super::surface::scale(self.decibels)
        }
        else
        {
            scale_text(self.decibels, pattern.peak_dbi)
        };
        let request = self.request;
        let source = pattern.clone();
        let series = self.tool_focus[0].track(command(control("radiation-cut-observable", "다음 관측량", 44), cx, move |view, project|
        {
            if !view.pattern.accepts(view.tab, request)
                || !view.pattern.pattern.as_ref().is_some_and(|current| Rc::ptr_eq(current, &source))
            {
                return None;
            }
            view.pattern.observable = (view.pattern.observable + 1) % SERIES.len();
            view.load_radiation(project);
            view.pattern.retry_focus()
        }));
        let units = self.tool_focus[1].track(command(control("radiation-cut-scale", "선형·dB 전환", 45), cx, move |view, _|
        {
            if view.pattern.accepts(view.tab, request)
            {
                view.pattern.decibels = !view.pattern.decibels;
            }
            None
        }));
        div().min_w_0().flex().flex_col().gap_1()
            .child(div().flex().flex_wrap().items_center().gap_2()
                .child(status("radiation-cut-mode", format!("{name} · {scale}"))).child(series).child(units))
            .child(div().flex().flex_wrap().items_center().gap_2()
                .child(status("radiation-cut-selected-plane", format!("선택 φ {}°", pattern.phi_deg[selected]))
                    .text_color(rgb(0x1157b3)))
                .when(!self.show_surface, |line|
                {
                    let text = comparison.map_or_else(|| "φ + 90° 미기록".to_owned(), |other| format!("직교 φ {}°", pattern.phi_deg[other]));
                    line.child(status("radiation-cut-orthogonal-plane", text).text_color(rgb(0x9a4819)))
                })
                .when(count > 1, |line|
                {
                    line.children([("radiation-cut-phi-prev", previous), ("radiation-cut-phi-next", next)]
                        .into_iter().enumerate().map(|(index, (id, title))|
                        {
                            let button = control(id, title, 46 + index as isize);
                            self.tool_focus[2 + index].track(command(button, cx, move |view, _|
                            {
                                if !view.pattern.accepts(view.tab, request)
                                {
                                    return None;
                                }
                                let [theta, phi] = view.radiation.direction();
                                if let Some(plane) = adjacent_plane(phi, count, index == 1)
                                {
                                    view.radiation.select_direction(theta, plane);
                                }
                                None
                            }))
                        }))
                }))
    }

    /// @brief 같은 표본으로 평면과 입체를 그리고 조건 패널을 도표 안에 중첩하지 않는다.
    pub(super) fn figure(
        &self, pattern: &Rc<RadiationPattern>, marker: [usize; 2], indices: [Option<usize>; 4], cx: &mut Context<Workspace>,
    ) -> Stateful<Div>
    {
        let area = div().id("radiation-pattern-figure-area").anchor_scroll(Some(self.chart_anchor.clone()))
            .min_w_0().w_full().flex().gap_1();
        let name = SERIES[self.observable].1;
        let draw = pattern.clone();
        let decibels = self.decibels;
        if self.show_surface
        {
            return area.flex_col().child(self.surface.render(draw, marker, decibels, name, &self.chart_focus, self.request, cx));
        }
        let [theta, phi] = marker;
        let scale = scale_text(decibels, pattern.peak_dbi);
        let description = format!("방사 극좌표 · {name} · {scale} · 30도 눈금 · 선택 평면 φ {}도 · θ {}도",
            pattern.phi_deg[phi], pattern.theta_deg[theta]);
        let (height, side_by_side) = cut_layout(self.viewport.bounds().size);
        let chart = interaction::chart(draw, marker, indices, decibels, description, &self.chart_focus, cx)
            .h(height).flex_none().when(side_by_side, |chart| chart.w(relative(0.48)))
            .when(!side_by_side, |chart| chart.w_full());
        let guide = div().min_w_0().flex().flex_col().gap_1()
            .when(side_by_side, |guide| guide.flex_1().gap_2())
            .child(status("radiation-cut-navigation", interaction::GUIDE.to_owned()).text_color(rgb(0x1157b3)))
            .child(status("radiation-cut-axis", "위쪽 θ 0° · 오른쪽 90° · 아래쪽 180° · 왼쪽 반대 φ".to_owned()))
            .child(div().id("radiation-cut-legend").accessibility_id("radiation-cut-legend").role(Role::Label)
                .aria_value("실선은 선택 평면, 점선은 직교 평면입니다. 기록하지 않은 방향은 그리지 않습니다.")
                .flex().text_sm().when(side_by_side, |legend| legend.flex_col().gap_1())
                .when(!side_by_side, |legend| legend.flex_wrap().gap_3())
                .child(div().text_color(rgb(0x1157b3)).child("실선 · 선택 평면"))
                .child(div().text_color(rgb(0x9a4819)).child("점선 · 직교 평면"))
                .child("미기록 방향은 생략"));
        area.when(side_by_side, |row| row.items_center().gap_3()).when(!side_by_side, |column| column.flex_col())
            .child(chart).child(guide)
    }
}

/// @brief 짧은 본문은 안내를 원 옆에 두어 반경을 확보한다. 세로 배치는 안내 세 줄과 간격을 남긴다.
pub(super) fn cut_layout(viewport: Size<Pixels>) -> (Pixels, bool)
{
    let side_by_side = viewport.height < px(470.) && viewport.width >= px(600.);
    let reserve = if side_by_side { px(16.) } else { px(120.) };
    ((viewport.height - reserve).clamp(px(140.), px(350.)), side_by_side)
}

/// @brief φ 방향은 순환하며 빈 격자나 유효 범위 밖의 선택은 이동하지 않는다.
pub(super) fn adjacent_plane(index: usize, count: usize, forward: bool) -> Option<usize>
{
    if index >= count
    {
        return None;
    }
    if forward
    {
        return Some((index + 1) % count);
    }
    Some(index.checked_sub(1).unwrap_or(count - 1))
}

/// @brief 상대 dB와 절대 dBi의 상한을 구분하고 선형 표시는 정규화 진폭으로 안내한다.
pub(super) fn scale_text(decibels: bool, peak: Option<f64>) -> String
{
    if !decibels
    {
        return "정규화 진폭 0~1".to_owned();
    }
    let ceiling = peak.unwrap_or(0.);
    let unit = if peak.is_some()
    {
        "dBi"
    }
    else
    {
        "dB"
    };
    format!("{:.2}~{ceiling:.2} {unit}", ceiling + FLOOR_DB)
}

//! @brief 중앙에 Smith 차트와 선택 표를 배치하고 고정한 원본과 포트 조건은 오른쪽에 표시한다.

use super::{PAGE_SIZE, SmithView, array};
use super::marker::{frequency, marker_table};
use crate::result_view::{ResultView, action_with_focus, network::impedance, source_conditions, status};
use crate::workspace::{FocusTarget, Workspace, control};
use gpui::{AccessibleAction, Context, Div, FocusHandle, Role, div, prelude::*, px, rgb};
use serde_json::Value;
use tracewave_core::Project;

impl SmithView
{
    /// @brief 결과 조건에서 선택 표본의 기준 임피던스와 같은 포트의 기준면을 대조한다.
    pub(in crate::result_view) fn properties(&self, detail: &Value, identity: Div) -> Div
    {
        let Some(sample) = array(&self.page["points"]).get(self.marker) else
        {
            return div().p_2().child(identity);
        };
        let descriptor = &detail["descriptor"];
        let name = descriptor["port_names"][self.port].as_str().unwrap_or("포트 이름 미정");
        let plane = descriptor["reference_planes"][self.port].as_str().unwrap_or("미정");
        let reference = format!("포트 {name} (Z0 {})", impedance(&sample["z0_ohm"]));
        div().min_w_0().flex().flex_col().gap_2()
            .child(source_conditions("smith", detail, identity, reference).w_full().border_0().bg(rgb(0xffffff)))
            .child(status("smith-selected-plane", format!("선택 포트 기준면 {plane}")).px_2())
            .child(status("smith-transform-note", "Z0 변경은 원본을 보존하는 파생 변환입니다.".to_owned())
                .mx_2().p_2().bg(rgb(0xeaf3ff)).text_color(rgb(0x1157b3)))
    }

    /// @brief 차트와 선택 표를 나란히 두고 중앙 영역이 좁아지면 표를 차트 아래에 배치한다.
    pub(in crate::result_view) fn render(&self, detail: &Value, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let context = format!("smith-{}-{}", self.port, self.admittance);
        let panel = div().id(super::super::workbench::command_group(detail, &context))
            .w_full().min_w_0().flex().flex_col().gap_2().text_sm().text_color(rgb(0x20344c));
        if let Some((index, error)) = &self.error
        {
            let index = *index;
            let text = format!("{}번 표본을 읽지 못했습니다. 원본을 확인한 뒤 다시 읽으십시오. {error}", index + 1);
            let request = self.retry;
            let button = control("smith-retry", "같은 표본 다시 읽기", 75).px_2().py_1().text_sm();
            let retry = crate::result_view::workbench::command(button, cx, move |view, project|
            {
                if !super::current_retry(request, view.smith.retry, index, view.smith.error.as_ref())
                {
                    return None;
                }
                view.smith.read(project, &view.detail, index);
                Some(view.smith.chart_focus.handle())
            });
            let message = div().id("smith-error").accessibility_id("smith-error")
                .role(Role::Alert).aria_label(text.clone()).child(text);
            let recovery = div().id(format!("smith-retry-{request}")).flex().flex_col().items_start().gap_2()
                .child(message).child(retry.track_focus(&self.chart_focus.handle()));
            return panel.child(self.chart_focus.track_input(recovery));
        }
        if detail["available_views"]["smith"] != true
        {
            return panel.child(status("smith-unavailable", "Smith 차트에는 기록된 대각 S 채널이 필요합니다.".to_owned()));
        }
        let points = array(&self.page["points"]);
        let Some(sample) = points.get(self.marker) else
        {
            return panel.child(status("smith-empty", "선택한 원본에 표시할 표본이 없습니다.".to_owned()));
        };
        let mode = if self.admittance
        {
            "정규화 어드미턴스"
        }
        else
        {
            "정규화 임피던스"
        };
        let descriptor = &detail["descriptor"];
        let name = descriptor["port_names"][self.port].as_str().unwrap_or("포트 이름 미정");
        let plane = descriptor["reference_planes"][self.port].as_str().unwrap_or("미정");
        let ports = array(&descriptor["port_ids"]).len();
        let port = self.port + 1;
        let channel = format!("S{port}{port} · {name} · 기준면 {plane}");
        let offset = self.page["offset"].as_u64().unwrap_or_default() as usize;
        let end = offset + points.len();
        let total = self.page["total"].as_u64().unwrap_or_default() as usize;
        let index = offset + self.marker;
        let title = format!("Smith 차트 · {channel} · {mode} · 표본 {}~{end}번 · 총 {total}개 · M1 {}", offset + 1, frequency(sample));
        let controls = div().flex().flex_wrap().items_center().gap_2()
            .child(status("smith-channel", channel))
            .when(ports > 1, |line|
            {
                line.child(command(&self.port_focus, "smith-port-next", "다음 포트", 76, cx, move |view, project|
                {
                    view.smith.port = (view.smith.port + 1) % ports;
                    view.smith.read(project, &view.detail, index);
                    None
                }))
            })
            .child(status("smith-mode", mode.to_owned()))
            .child(command(&self.grid_focus, "smith-grid-mode", "임피던스·어드미턴스 전환", 77, cx, move |view, project|
            {
                view.smith.admittance = !view.smith.admittance;
                view.smith.read(project, &view.detail, index);
                None
            }));
        let first = frequency(&points[0]);
        let last = frequency(&points[points.len() - 1]);
        let span = format!("{}–{last} · 표본 {}~{end}번 · 총 {total}개", first.trim_end_matches(" GHz"), offset + 1);
        let contents = div().min_w_0().flex().flex_col().gap_1()
            .child(self.plot(title, cx))
            .child(status("smith-frequency-span", span))
            .child(status("smith-chart-keys", format!("M1 · {}번 · {} · 좌우 방향키로 이동", index + 1, frequency(sample)))
                .text_color(rgb(0x1157b3)));
        let chart = div().id("smith-chart-area").min_w_0().flex_basis(px(390.)).flex_grow(3.)
            .child(self.chart_focus.track_input(contents));
        let compact = self.viewport.bounds().size.height < px(380.);
        let (table, notes) = marker_table(sample, self.admittance, index, total, compact);
        let marker = div().id("smith-marker-area").min_w_0().flex_basis(px(335.)).flex_grow(1.).flex().flex_col().gap_2()
            .child(self.browse(offset, total, cx))
            .child(self.marker_focus.track(div().id("smith-marker-focus").accessibility_id("smith-marker-focus").role(Role::Group)
                .aria_label(format!("Smith 선택 표본 · M1 · {}번 · 총 {total}개", index + 1))
                .border_1().border_color(rgb(0xffffff)).focus(|style| style.border_color(rgb(0x1464ce)))
                .child(table)))
            .child(notes);
        panel.child(controls).child(div().flex().flex_wrap().items_start().gap_3().child(chart).child(marker))
    }

    /// @brief 페이지가 사라지는 경계에서 반대쪽 페이지 단추로 초점을 넘긴다.
    fn browse(&self, offset: usize, total: usize, cx: &mut Context<Workspace>) -> Div
    {
        div().flex().flex_wrap().gap_1()
            .when(offset > 0, |line|
            {
                line.child(command(&self.previous_page, "smith-page-prev", "이전 페이지", 78, cx, move |view, project|
                {
                    view.smith.read(project, &view.detail, offset.saturating_sub(PAGE_SIZE));
                    (view.smith.page["offset"] == 0).then(|| view.smith.next_page.handle())
                }))
            })
            .when_some(self.page["next_offset"].as_u64(), |line, next|
            {
                line.child(command(&self.next_page, "smith-page-next", "다음 페이지", 79, cx, move |view, project|
                {
                    view.smith.read(project, &view.detail, next as usize);
                    (!view.smith.page.is_null() && view.smith.page["next_offset"].is_null()).then(|| view.smith.previous_page.handle())
                }))
            })
            .when(total > 1, |line|
            {
                line.child(command(&self.previous_sample, "smith-sample-prev", "이전 기록", 80, cx, |view, project|
                {
                    view.smith.step(project, &view.detail, false);
                    None
                }))
                .child(command(&self.next_sample, "smith-sample-next", "다음 기록", 81, cx, |view, project|
                {
                    view.smith.step(project, &view.detail, true);
                    None
                }))
            })
    }
}

/// @brief 화면 밖 단추의 중심을 대신 클릭하지 않고 키보드와 접근성 요청을 같은 명령으로 처리한다.
fn command(
    focus: &FocusTarget, id: &'static str, title: &'static str, order: isize, cx: &mut Context<Workspace>,
    handler: impl Fn(&mut ResultView, &Project) -> Option<FocusHandle> + Copy + 'static,
) -> Div
{
    let handler = move |view: &mut ResultView, project: &Project|
    {
        let focus = handler(view, project);
        if view.smith.error.is_some()
        {
            return Some(view.smith.chart_focus.handle());
        }
        focus
    };
    let invoke = cx.listener(move |view, _: &(), window, cx|
    {
        if let Some(handle) = view.update_results(handler).flatten()
        {
            handle.focus(window, cx);
        }
        cx.notify();
    });
    focus.track(control(id, title, order).px_2().py_1().text_sm()
        .on_click(action_with_focus(cx, handler))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| invoke(&(), window, cx)))
}

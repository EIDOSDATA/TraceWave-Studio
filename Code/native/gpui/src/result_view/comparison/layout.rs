//! @brief 비교 원본과 궤적은 중앙 작업 영역에, 고정한 비교 조건은 오른쪽 속성에 배치한다.

use super::{ComparisonView, Workspace, array, conditions, tables::difference_table};
use crate::result_view::{network::comparison_plot, status, workbench::command};
use crate::workspace::control;
use gpui::{Context, Div, Role, div, prelude::*, rgb};
use serde_json::Value;

impl ComparisonView
{
    /// @brief 보고서, 조건 조회와 후보 검토를 각각의 고정된 원본으로 연다.
    /// @details 조회별로 본문의 GPUI 식별자를 바꾸고 개별 단추의 접근성 이름과 식별자는 유지한다.
    pub(in crate::result_view) fn render(&self, pending: &Value, cx: &mut Context<Workspace>) -> Div
    {
        if let Some(report) = self.report.render(cx)
        {
            return report;
        }
        if let Some(panel) = self.installation_panel(cx)
        {
            return panel;
        }
        let measured = self.has_record();
        let title = pending["label"].as_str().map_or_else(|| "목록에서 결과 원본을 고르십시오.".to_owned(),
            |label| format!("선택한 원본 {label}"));
        let mut panel = div().w_full().min_w_0().flex().flex_col().gap_2()
            .when(pending.is_object() || !measured, |panel|
            {
                panel.child(div().flex().flex_wrap().items_center().justify_between().gap_2()
                    .child(status("comparison-pending", title))
                    .when(pending.is_object(), |line| line.child(self.slots(pending, cx))))
            });
        if let Some(curves) = self.curve_panel(cx)
        {
            panel = panel.child(curves);
        }
        if measured
        {
            let names = ["기준 A", "비교 B"];
            let names = self.original.iter().enumerate().map(|(index, source)|
            {
                let id = if index == 0
                {
                    "comparison-name-a"
                }
                else
                {
                    "comparison-name-b"
                };
                let name = source["label"].as_str().unwrap_or("미선택");
                status(id, format!("{} {name}", names[index]))
            });
            let title = if self.show_identity
            {
                "원본 식별자 접기"
            }
            else
            {
                "원본 식별자 펼치기"
            };
            let button = control("comparison-identity", title, 84).aria_expanded(self.show_identity);
            panel = panel.child(div().flex().flex_col().gap_1().children(names))
                .child(self.identity_focus.track(command(button, cx, |view, _|
                {
                    view.comparison.show_identity = !view.comparison.show_identity;
                    Some(view.comparison.identity_focus.handle())
                })));
        }
        if !measured || self.show_identity
        {
            panel = panel.child(self.sources());
        }
        if self.original.iter().all(Value::is_object)
        {
            panel = panel.child(self.mapping(cx)).child(self.queries(cx));
        }
        if let Some(recovery) = self.recovery(cx)
        {
            panel = panel.child(recovery);
        }
        if self.pages.page.is_object()
        {
            let column = if self.pages.conditions
            {
                "items"
            }
            else
            {
                "points"
            };
            let rows = array(&self.pages.page[column]);
            panel = panel.child(self.page_controls(rows.len(), cx));
            if self.pages.conditions
            {
                panel = panel.child(conditions(rows)).when(rows.len() > 1, |panel|
                {
                    panel.child(div().flex().child(self.edge(true, rows.len(), cx)))
                }).when(measured, |panel|
                {
                    panel.child(status("comparison-measurement-scope", "불확도 전파 미수행 · 실측 일치 판정 보류".to_owned()))
                });
            }
            else
            {
                let unit = match (self.pages.page["parameter_kind"].as_str(), self.pages.page["unit"].as_str())
                {
                    (Some("S"), _) => "dB",
                    (_, Some("ohm")) => "Ω",
                    (_, Some(unit)) => unit,
                    _ => "",
                };
                if !self.pages.trace.is_empty()
                {
                    panel = panel.child(div().id("comparison-chart-area").anchor_scroll(Some(self.chart.anchor.clone()))
                        .w_full().min_w_0().child(comparison_plot(&self.pages.trace, unit, &self.chart.focus)));
                }
                if measured
                {
                    panel = panel.child(status("comparison-measurement-scope",
                        "교정·기준면과 제출한 불확도를 확인하십시오. 실측 일치 판정은 보류합니다.".to_owned())
                        .p_2().bg(rgb(0xfff6e6)).text_color(rgb(0x85450b)));
                }
                panel = panel.child(difference_table(rows, &self.pages.trace, unit));
            }
        }
        if self.pages.failure.is_none() && let Some(candidates) = self.candidates(cx)
        {
            panel = panel.child(candidates);
        }
        if let Some(error) = self.adoption_error.as_ref()
        {
            let alert = div().id("comparison-error").accessibility_id("comparison-error").role(Role::Alert)
                .aria_label(error.clone()).p_2().bg(rgb(0xffefed)).text_color(rgb(0x91251e))
                .border_1().border_color(rgb(0xffefed)).focus(|style| style.border_color(rgb(0x91251e)))
                .child(error.clone());
            panel = panel.child(self.alert.track(alert));
        }
        div().min_w_0().child(div().id(format!("comparison-{}", self.pages.generation)).child(panel))
    }
}

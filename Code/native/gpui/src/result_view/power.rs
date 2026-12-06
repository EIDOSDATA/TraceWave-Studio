//! @brief 봉인한 전력 성분의 관측 주파수, 효율의 분모와 실제 기록 상태를 표시한다.

use gpui::{Context, Div, FocusHandle, Role, ScrollAnchor, ScrollHandle, Stateful, Subscription, Window, div, prelude::*, px};
use serde_json::Value;

use super::network::impedance;
use super::{ResultView, array, power_row, source_conditions, status, table_with_spans, warnings};
use crate::workspace::{Workspace, scroll_focus, section_title};

pub(super) struct PowerView
{
    table_focus: FocusHandle,
    efficiency_focus: FocusHandle,
    table_anchor: ScrollAnchor,
    efficiency_anchor: ScrollAnchor,
    _scroll: [Subscription; 2],
}

impl PowerView
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let table_focus = cx.focus_handle().tab_index(35).tab_stop(true);
        let efficiency_focus = cx.focus_handle().tab_index(36).tab_stop(true);
        let table_anchor = ScrollAnchor::for_handle(scroll.clone());
        let efficiency_anchor = ScrollAnchor::for_handle(scroll.clone());
        let subscriptions = [
            scroll_focus(&table_focus, &table_anchor, window, cx),
            scroll_focus(&efficiency_focus, &efficiency_anchor, window, cx),
        ];
        Self { table_focus, efficiency_focus, table_anchor, efficiency_anchor, _scroll:subscriptions }
    }

    pub(super) fn render(&self, view: &ResultView, cx: &mut Context<Workspace>) -> Div
    {
        let detail = &view.detail;
        let metrics = &view.metrics;
        let conditions = source_conditions("power", detail, view.source_identity(), reference(&detail["descriptor"]));
        let samples = array(&metrics["rows"]);
        let selected = samples.get(view.frequency).and_then(|sample| sample["frequency_hz"].as_f64().map(|frequency| (sample, frequency)));
        let main = div().flex_1().min_w(px(310.)).flex().flex_col().gap_2();
        let main = match selected
        {
            Some((sample, frequency)) if metrics["status"] != "unavailable" => main
                .child(view.frequency_controls(samples.len(), frequency, cx))
                .child(self.components_table(metrics, sample, frequency))
                .child(self.efficiency_table(metrics, frequency))
                .children(array(&sample["reasons"]).iter().filter_map(Value::as_str).enumerate()
                    .map(|(index, text)| status(format!("result-power-reason-{index}"), text.to_owned()))),
            _ if view.error.is_none() => main.child(super::empty::recording_status("result-power-state","전력과 효율 미기록")),
            _ => main,
        };
        div().flex().flex_wrap().items_start().gap_3()
            .child(main.child(warnings(metrics)))
            .child(conditions)
    }

    /// @brief 독립 적분 원문이 미기록인 전력 항목에는 빈 값과 상태를 표시한다.
    fn components_table(&self, metrics: &Value, sample: &Value, frequency: f64) -> Stateful<Div>
    {
        div().id("result-power-focus").accessibility_id("result-power-focus").role(Role::Group)
            .aria_label("관측 주파수의 전력 성분").track_focus(&self.table_focus).anchor_scroll(Some(self.table_anchor.clone()))
            .flex().flex_col().gap_1().child(section_title("전력 성분"))
            .child(table_with_spans("result-power-table", "전력 성분 표", &["성분", "기록 값", "기준", "상태"],
                &[3, 4, 2, 3], component_rows(metrics, sample, frequency)))
    }

    fn efficiency_table(&self, metrics: &Value, frequency: f64) -> Stateful<Div>
    {
        let rows = matching(metrics, frequency).filter(|row| !power_component(row)).map(power_row).collect();
        div().id("result-efficiency-focus").accessibility_id("result-efficiency-focus").role(Role::Group)
            .aria_label("관측 주파수의 효율과 지향성").track_focus(&self.efficiency_focus)
            .anchor_scroll(Some(self.efficiency_anchor.clone()))
            .flex().flex_col().gap_1().child(section_title("효율과 방사 지표"))
            .child(table_with_spans("result-efficiency-table", "효율과 방사 지표 표", &["성분", "기록 값", "분모", "상태"],
                &[3, 3, 2, 3], rows))
    }
}

fn component_rows(metrics: &Value, sample: &Value, frequency: f64) -> Vec<(String, Vec<String>)>
{
    let mut rows: Vec<_> = matching(metrics, frequency).filter(|row| power_component(row)).map(power_row).collect();
    if array(&sample["independent_losses"]).is_empty()
    {
        let losses = [("conductor", "도체 독립 손실"), ("dielectric", "유전체 독립 손실")];
        rows.extend(losses.into_iter().map(|(id, title)| (format!("result-power-{id}-loss"),
            vec![title.to_owned(), "—".to_owned(), "독립 흡수 적분".to_owned(), "미기록".to_owned()])));
    }
    rows
}

fn power_component(row: &Value) -> bool
{
    row["unit"] == "W*s^2" || row["key"] == "relative_residual"
}

fn matching(metrics: &Value, frequency: f64) -> impl Iterator<Item = &Value>
{
    array(&metrics["table_rows"]).iter().filter(move |row| row["frequency_hz"].as_f64() == Some(frequency))
}

pub(super) fn reference(descriptor: &Value) -> String
{
    if descriptor["z0_frequency_dependent"] == true
    {
        return "포트 / Z0 · 주파수별 회로망 기록".to_owned();
    }
    let names = array(&descriptor["port_names"]);
    let values = array(&descriptor["z0_ohm"]);
    let ports = names.iter().enumerate().filter_map(|(index, name)| {
        let name = name.as_str()?;
        Some(format!("{name} / {}", impedance(values.get(index).unwrap_or(&Value::Null))))
    }).collect::<Vec<_>>();
    if ports.is_empty()
    {
        return "포트 / Z0 미기록".to_owned();
    }
    format!("포트 / Z0 {}", ports.join(" · "))
}

#[cfg(test)]
mod tests
{
    use super::component_rows;
    use serde_json::json;

    #[test]
    fn displays_recorded_signed_residual_and_missing_independent_losses()
    {
        let metrics = json!({"table_rows":[
            {"frequency_hz":2500000000.,"key":"residual","label":"전력 수지 잔차","unit":"W*s^2",
                "state":"computed_unvalidated","value":-2e-30},
            {"frequency_hz":2800000000.,"key":"residual","label":"전력 수지 잔차","unit":"W*s^2",
                "state":"not_recorded","value":null},
            {"frequency_hz":2500000000.,"key":"total_efficiency","label":"총 효율","unit":"%",
                "state":"computed_unvalidated","value":1.,"denominator":"incident"},
        ]});
        let sample = json!({"independent_losses":[]});
        let rows = component_rows(&metrics, &sample, 2500000000.);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].1[1], "-2.00000000e-30 W·s²");
        assert!(rows[1..].iter().all(|(_, cells)| cells[1] == "—" && cells[3] == "미기록"));
        let later = component_rows(&metrics, &sample, 2800000000.);
        assert_eq!(later[0].1[1], "—");
        assert_eq!(later[0].1[3], "미기록");
    }
}

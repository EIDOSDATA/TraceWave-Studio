//! @brief 기준과 비교 원본을 고정하고 정확 주파수의 차이와 조건을 읽는다.

use gpui::{
    Context, Div, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*, px, rgb,
};
use serde_json::{Value, json};
use tracewave_core::{ComparisonPoint, ComparisonQuery, ComplexComparison, Project};

use super::{action, action_with_focus, array, source_button, status, table};
use super::measurement::comparison_report::{self, ReportView};
use super::network::{comparison_plot, scalar};
use crate::workspace::{Workspace, control, scroll_focus_if, section_title};

const PAGE_SIZE: usize = 8;

pub(super) struct ComparisonView
{
    original: [Value; 2],
    channel: [usize; 2],
    order: Vec<usize>,
    show_identity: bool,
    show_conditions: bool,
    page: Value,
    trace: Vec<ComparisonPoint>,
    previous: FocusHandle,
    next: FocusHandle,
    chart_focus: FocusHandle,
    page_scroll: ScrollAnchor,
    chart_scroll: ScrollAnchor,
    _scroll: [Subscription; 3],
    error: Option<String>,
    pub(super) report: ReportView,
}

impl ComparisonView
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let previous = cx.focus_handle().tab_index(104).tab_stop(true);
        let next = cx.focus_handle().tab_index(105).tab_stop(true);
        let chart_focus = cx.focus_handle().tab_index(106).tab_stop(true);
        let page_scroll = ScrollAnchor::for_handle(scroll.clone());
        let chart_scroll = ScrollAnchor::for_handle(scroll.clone());
        let subscriptions = [
            scroll_focus_if(&previous, &page_scroll, Window::last_input_was_keyboard, window, cx),
            scroll_focus_if(&next, &page_scroll, Window::last_input_was_keyboard, window, cx),
            scroll_focus_if(&chart_focus, &chart_scroll, Window::last_input_was_keyboard, window, cx),
        ];
        Self {
            original: [Value::Null, Value::Null],
            channel: [0, 0],
            order: Vec::new(),
            show_identity: false,
            show_conditions: false,
            page: Value::Null,
            trace: Vec::new(),
            previous,
            next,
            chart_focus,
            page_scroll,
            chart_scroll,
            _scroll: subscriptions,
            error: None,
            report: ReportView::new(cx),
        }
    }

    /// @brief 선택한 원본과 고정 식별자를 다른 목록에서 선택한 자료와 함께 보존한다.
    fn capture(&mut self, slot: usize, detail: Value)
    {
        self.original[slot] = detail;
        self.channel = [0, 0];
        self.clear();
        let [left, right] = self.original.each_ref().map(|source| array(&source["descriptor"]["port_ids"]));
        self.order = match left.len() == right.len()
        {
            true => left.iter().map(|id| right.iter().position(|candidate| candidate == id)).collect::<Option<Vec<_>>>()
                .unwrap_or_else(|| (0..left.len()).collect()),
            false => Vec::new(),
        };
    }

    /// @brief 선택한 측정 기록의 생성 개정과 원본을 비교 슬롯에 함께 고정한다.
    pub(super) fn capture_record(&mut self, slot: usize, detail: &Value)
    {
        self.capture(slot, json!({"label":detail["summary"]["name"], "source":detail["source"],
            "pin":detail["pin"], "source_revision":detail["source_revision"],
            "descriptor":detail["descriptor"], "record_ref":detail["record_ref"]}));
    }

    pub(super) fn captured_record(&self, slot: usize) -> Option<&str>
    {
        let detail = &self.original[slot];
        if detail["record_ref"].is_object()
        {
            return detail["label"].as_str();
        }
        None
    }

    pub(super) fn has_record(&self) -> bool
    {
        self.original.iter().any(|detail| detail["record_ref"].is_object())
    }

    pub(super) fn has_draft(&self) -> bool
    {
        self.report.has_draft()
    }

    /// @brief 화면 비교와 보고서가 같은 고정 포트 대응과 채널을 사용한다.
    pub(super) fn measurement_specification(&self) -> Value
    {
        let [left, right] = self.original.each_ref().map(|detail|
            json!({"source":detail["source"], "pin":detail["pin"], "record":detail["record_ref"]}));
        json!({"left":left, "right":right, "row":self.channel[0], "column":self.channel[1],
            "right_port_order":self.order, "frequency_policy":"exact_only"})
    }

    fn clear(&mut self)
    {
        self.page = Value::Null;
        self.trace.clear();
        self.error = None;
    }

    fn set_mapping(&mut self, left: usize)
    {
        let next = (self.order[left] + 1) % self.order.len();
        if let Some(previous) = self.order.iter().position(|&value| value == next)
        {
            self.order.swap(left, previous);
            self.clear();
        }
    }

    fn read(&mut self, project: &Project, offset: usize)
    {
        let result = if self.has_record()
        {
            let mut input = self.measurement_specification();
            if self.show_conditions
            {
                project.compare_measurement_workbench("measurement.conditions",
                    &json!({"left":input["left"], "right":input["right"], "offset":offset, "limit":PAGE_SIZE}))
            }
            else
            {
                input["offset"] = json!(offset);
                input["limit"] = json!(PAGE_SIZE);
                project.compare_measurement_workbench("measurement.compare", &input)
            }
        }
        else
        {
            let [a, b] = self.original.each_ref().map(|detail| json!({"source":detail["source"],"pin":detail["pin"]}));
            if self.show_conditions
            {
                project.compare_results(&a, &b, ComparisonQuery::Conditions { offset, limit: PAGE_SIZE })
                    .map(|page| (page, Vec::new()))
            }
            else
            {
                project.compare_result_plot(&a, &b, ComplexComparison {
                    channel: self.channel, right_port_order: self.order.clone(), offset, limit: PAGE_SIZE,
                })
            }
        };
        match result
        {
            Ok((page, trace)) =>
            {
                self.page = page;
                self.trace = trace;
                self.error = None;
            }
            Err(error) =>
            {
                self.clear();
                self.error = Some(error.to_string());
            }
        }
    }

    pub(super) fn render(&self, pending: &Value, cx: &mut Context<Workspace>) -> Div
    {
        if let Some(report) = self.report.render(cx)
        {
            return report;
        }
        let measured = self.has_record();
        let title = pending["label"].as_str().map_or_else(|| "목록에서 결과 원본을 고르십시오.".to_owned(), |label|
            format!("선택한 원본 {label}"));
        let mut panel = div().w_full().flex().flex_col().gap_2()
            .when(pending.is_object() || !measured, |panel| panel.child(status("comparison-pending", title)));
        if pending.is_object()
        {
            panel = panel.child(div().flex().flex_wrap().gap_2()
                .child(control("comparison-select-a", "기준 A로 선택", 82).on_click(action(cx, |view, _| {
                    view.comparison.capture(0, view.detail.clone());
                })))
                .child(control("comparison-select-b", "비교 B로 선택", 83).on_click(action(cx, |view, _| {
                    view.comparison.capture(1, view.detail.clone());
                }))));
        }
        let names = ["기준 A", "비교 B"];
        let ids = ["comparison-source-a", "comparison-source-b"];
        if measured
        {
            let names = self.original.iter().enumerate().map(|(index, source)| {
                let id = if index == 0 { "comparison-name-a" } else { "comparison-name-b" };
                let name = source["label"].as_str().unwrap_or("미선택");
                status(id, format!("{} {name}", names[index]))
            });
            let disclosure = if self.show_identity { "원본 식별자 접기" } else { "원본 식별자 펼치기" };
            panel = panel.child(div().flex().flex_col().gap_1().children(names))
                .child(control("comparison-identity", disclosure, 84)
                    .on_click(action(cx, |view, _| view.comparison.show_identity = !view.comparison.show_identity)));
        }
        let slot_rows = self.original.iter().enumerate().map(|(index, source)| {
            let text = |value: &Value| value.as_str().unwrap_or("미선택").to_owned();
            let mut digest = source["pin"]["dataset_sha256"].as_str().map_or_else(|| "미선택".to_owned(), split_hash);
            let mut label = text(&source["label"]);
            if let Some(snapshot) = source["source"]["snapshot_id"].as_str()
            {
                label.push_str(&format!("\n보존 스냅샷 {snapshot}"));
            }
            if let Some(record_id) = source["record_ref"]["id"].as_str()
            {
                let revision = text(&source["record_ref"]["revision_id"]);
                label.push_str(&format!("\n측정 기록 {record_id}\n기록 생성 개정 {revision}"));
                if let Some(hash) = source["record_ref"]["sha256"].as_str()
                {
                    digest.push_str(&format!("\n기록\n{}", split_hash(hash)));
                }
            }
            (ids[index].to_owned(), vec![names[index].to_owned(), label,
                text(&source["source_revision"]["id"]), digest])
        }).collect();
        let hash_column = if measured { "고정 SHA-256" } else { "자료 SHA-256" };
        panel = panel.when(!measured || self.show_identity, |panel|
            panel.child(table("comparison-source-table", "고정 비교 원본", &["자료", "원본 이름", "입력 개정", hash_column], slot_rows)));
        if self.original.iter().any(Value::is_null)
        {
            return panel;
        }
        let [left, right] = self.original.each_ref().map(|detail| &detail["descriptor"]);
        let ports = array(&left["port_ids"]).len();
        let [row, column] = self.channel;
        let kind = left["parameter_kind"].as_str().unwrap_or_default();
        let selection = format!("비교 채널 {kind}{}{}", row + 1, column + 1);
        let choices = self.order.iter().copied().enumerate().map(|(index, right_index)| {
            let left_port = port_name(left, index);
            let right_port = port_name(right, right_index);
            source_button(format!("comparison-port-{index}"), format!("A {left_port} → B {right_port}"), index, false)
                .tab_index(85 + index as isize).on_click(action(cx, move |view, _| view.comparison.set_mapping(index)))
        });
        panel = panel.when(self.order.len() == 1, |panel| panel.child(status("comparison-port-0",
            format!("A {} → B {}", port_name(left, 0), port_name(right, 0)))))
            .when(self.order.len() > 1, |panel| panel
            .child(status("comparison-mapping", "왼쪽 포트와 오른쪽 포트의 대응".to_owned()))
            .child(div().flex().flex_wrap().gap_2().children(choices)))
            .child(div().flex().flex_wrap().items_center().gap_2()
                .child(status("comparison-channel", selection))
                .when(ports > 1, |line| line
                    .child(control("comparison-channel-row", "다음 출력 포트", 97).on_click(action(cx, move |view, _| {
                        view.comparison.channel[0] = (view.comparison.channel[0] + 1) % ports;
                        view.comparison.clear();
                    })))
                    .child(control("comparison-channel-column", "다음 입력 포트", 98).on_click(action(cx, move |view, _| {
                        view.comparison.channel[1] = (view.comparison.channel[1] + 1) % ports;
                        view.comparison.clear();
                    })))))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("comparison-run", "복소 차이 보기", 99).on_click(action(cx, |view, project| {
                    view.comparison.show_conditions = false;
                    view.comparison.read(project, 0);
                })))
                .child(control("comparison-conditions", "조건 비교 보기", 100).on_click(action(cx, |view, project| {
                    view.comparison.show_conditions = true;
                    view.comparison.read(project, 0);
                })))
                .when(measured, |line| line.child(comparison_report::prepare_button(&self.report,cx))));
        if let Some(error) = &self.error
        {
            return panel.child(div().id("comparison-error").accessibility_id("comparison-error").role(Role::Alert)
                .aria_label(error.clone()).child(error.clone()));
        }
        if self.page.is_null()
        {
            return panel;
        }
        let items = if self.show_conditions { "items" } else { "points" };
        let rows = array(&self.page[items]);
        let offset = self.page["offset"].as_u64().unwrap_or_default() as usize;
        let total = self.page["total"].as_u64().unwrap_or_default();
        let next = self.page["next_offset"].as_u64();
        let range = if rows.is_empty() { format!("0 / {total}건") } else { format!("{}–{} / {total}건", offset + 1, offset + rows.len()) };
        panel.child(status("comparison-range", range))
            .child(div().id("comparison-page-controls").anchor_scroll(Some(self.page_scroll.clone())).flex().gap_2()
                .when(offset > 0, |line| line.child(
                    control("comparison-page-prev", "이전 비교 페이지", 104).track_focus(&self.previous)
                        .on_click(action_with_focus(cx, move |view, project| {
                            view.comparison.read(project, offset.saturating_sub(PAGE_SIZE));
                            (view.comparison.page["offset"] == 0).then(|| view.comparison.next.clone())
                        })),
                ))
                .when_some(next, |line, next| line.child(
                    control("comparison-page-next", "다음 비교 페이지", 105).track_focus(&self.next)
                        .on_click(action_with_focus(cx, move |view, project| {
                            view.comparison.read(project, next as usize);
                            view.comparison.page["next_offset"].is_null().then(|| view.comparison.previous.clone())
                        })),
                )))
            .child(if self.show_conditions { conditions(rows) } else { self.differences(rows) })
            .when(measured && self.show_conditions, |panel| panel.child(status("comparison-measurement-scope",
                "불확도 전파 미수행 · 실측 일치 판정 보류".to_owned())))
    }

    /// @brief 주파수 표본 범위와 고정 비교의 근거를 그래프 및 표 곁에 표시한다.
    fn differences(&self, rows: &[Value]) -> Div
    {
        let page = &self.page;
        let unit = match (page["parameter_kind"].as_str(), page["unit"].as_str())
        {
            (Some("S"), _) => "dB",
            (_, Some("ohm")) => "Ω",
            (_, Some(unit)) => unit,
            _ => "",
        };
        let comparability = if page["math_comparability"]["status"] == "not_comparable"
        {
            "회로망 비교 조건 불일치"
        }
        else
        {
            "같은 주파수의 직접 표본 비교"
        };
        let common = rows.iter().filter(|row| row["right_index"].is_u64()).count();
        let comparable = rows.iter().filter(|row| row["status"] == "comparable").count();
        let context = &page["measurement_context"];
        let conditions = comparison_conditions_panel().child(section_title(if context.is_object() { "측정 조건" } else { "비교 조건" }))
            .child(status("comparison-math", comparability.to_owned()))
            .child(status("comparison-common", format!("이 페이지 공통 주파수 {common} / {}개", rows.len())))
            .child(status("comparison-comparable", format!("복소 차이 계산 {comparable} / {}개", rows.len())))
            .when(context.is_object(), |view| view.child(measurement_context(context)))
            .when(context.is_null(), |view| {
                view.child(status("comparison-physics", "독립 물리 비교 검증 미확립".to_owned()))
            })
            .when(self.original.iter().any(|detail| detail["source"]["kind"] == "sweep"), |view| {
                view.child(status("comparison-candidate-adoption", "후보 채택은 설계 스윕에서 변경 내용을 검토한 뒤 적용합니다.".to_owned()))
            });
        div().flex().flex_col().gap_2()
            .child(div().id("comparison-chart-area").anchor_scroll(Some(self.chart_scroll.clone()))
                .flex().flex_wrap().items_start().gap_3()
                .when(!self.trace.is_empty(), |view| view.child(div().min_w(px(300.)).flex_1()
                    .child(comparison_plot(&self.trace, unit, &self.chart_focus))))
                .child(conditions))
            .child(difference_table(rows, &self.trace, unit))
    }
}

pub(in crate::result_view) fn comparison_conditions_panel() -> gpui::Stateful<Div>
{
    div().id("comparison-summary").accessibility_id("comparison-summary").role(Role::Group)
        .aria_label("고정 원본 비교 조건").w(px(234.)).max_w_full().flex_none().flex().flex_col().gap_2().p_2()
        .bg(rgb(0xf8fafc)).border_1().rounded(px(4.)).border_color(rgb(0xd0d8e3))
}

/// @brief 비교의 실제 고정 기록과 보고서에 함께 보존된 측정 조건을 표시한다.
pub(in crate::result_view) fn measurement_context(context: &Value) -> Div
{
    let mut panel = div().flex().flex_col().gap_2();
    for (side, label) in [("left", "기준 A"), ("right", "비교 B")]
    {
        let source = &context[side];
        let summary = &source["summary"];
        if source["record"].is_null()
        {
            panel = panel.child(status(format!("comparison-{side}-specimen"), format!("{label} · 측정 기록 미지정")));
            continue;
        }
        let field = |key: &str| summary[key].as_str().unwrap_or("미정");
        let class = match summary["data_class"].as_str()
        {
            Some("synthetic_fixture") => "합성 검증 자료",
            Some("measurement") => "사용자 제출 측정",
            _ => "자료 분류 미정",
        };
        panel = panel.child(status(format!("comparison-{side}-specimen"), format!("{label} · 시료 {} · {class}", field("specimen"))))
            .child(status(format!("comparison-{side}-calibration"), format!("교정 {} · 기준면 {}", field("calibration"), field("reference_planes"))))
            .child(status(format!("comparison-{side}-uncertainty"), format!("불확도 {}", field("uncertainty"))))
            .when(summary["context_status"] == "incompatible_scope", |view| {
                view.child(status(format!("comparison-{side}-scope"), "교정 범위 또는 기준면 차이".to_owned()))
            });
    }
    panel.when(context["physical_acceptance"] == "not_established", |view| {
        view.child(status("comparison-measurement-acceptance", "실측 일치 판정 보류".to_owned()))
    }).when(context["uncertainty_propagation"] == "not_performed", |view| {
        view.child(status("comparison-measurement-uncertainty", "불확도 전파 미수행".to_owned()))
    })
}

fn split_hash(hash: &str) -> String
{
    hash.as_bytes().chunks(20).filter_map(|part| std::str::from_utf8(part).ok()).collect::<Vec<_>>().join("\n")
}

fn port_name(descriptor: &Value, index: usize) -> String
{
    format!("{} {}", index + 1, descriptor["port_names"][index].as_str().unwrap_or("포트"))
}

pub(super) fn conditions(rows: &[Value]) -> Div
{
    let items = rows.iter().map(|row| {
        let field = row["field"].as_str().unwrap_or_default();
        let text = |key: &str| row[key].as_str().unwrap_or("미정").to_owned();
        let state = match row["difference"].as_str()
        {
            Some("equal") => "일치",
            Some("different") => "다름",
            Some("one_unknown") => "한쪽 미정",
            _ => "양쪽 미정",
        };
        (format!("comparison-condition-{field}"), vec![text("label"), text("left_display"), text("right_display"), state.to_owned()])
    }).collect();
    div().child(table("comparison-condition-table", "두 원본의 기록 조건", &["조건", "기준 A", "비교 B", "상태"], items))
}

fn difference_table(rows: &[Value], trace: &[ComparisonPoint], unit: &str) -> gpui::Stateful<Div>
{
    let items = rows.iter().enumerate().map(|(position, row)| {
        let delta = difference_text(&row["difference_ri"]);
        let reason = row["reason"].as_str().unwrap_or_default();
        let frequency = row["frequency_hz"].as_f64().unwrap_or_default() / 1e9;
        let index = row["left_index"].as_u64().unwrap_or_default();
        let shown = trace.get(position).map_or([None; 2], |point| point.magnitude);
        let [left, right] = shown.map(|value|
            value.map_or_else(|| "미정".to_owned(), |number| format!("{} {unit}", scalar(number)).trim_end().to_owned()));
        (format!("comparison-sample-{index}"), vec![format!("{frequency:.9} GHz"), left, right, delta, reason.to_owned()])
    }).collect();
    table("comparison-difference-table", "두 원본의 복소 차이",
        &["주파수", "기준 A 크기", "비교 B 크기", "차이 B−A", "표본 상태"], items)
}

pub(super) fn difference_text(pair: &Value) -> String
{
    match (pair[0].as_f64(), pair[1].as_f64())
    {
        (Some(real), Some(imaginary)) => format!("{real:.8e} {imaginary:+.8e}j"),
        _ => "미정".to_owned(),
    }
}

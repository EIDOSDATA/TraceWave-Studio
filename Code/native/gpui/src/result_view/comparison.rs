//! @brief 기준과 비교 원본을 고정하고 정확 주파수의 차이와 조건을 읽는다.

use gpui::{Context, FocusHandle, ScrollHandle, Window};
use serde_json::{Value, json};
use tracewave_core::{ComparisonPoint, ComparisonQuery, ComplexComparison, Project};

use super::{array, workbench::same_result};
use super::measurement::{comparison_report::ReportView, editor::AnchoredControl};
use crate::workspace::{FocusTarget, Workspace};

mod candidate;
mod controls;
mod layout;
mod summary;
mod tables;

#[cfg(test)]
mod tests;

pub(super) use summary::{comparison_conditions_panel, measurement_context};
pub(super) use tables::{conditions, difference_text};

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
    slot_focus: [FocusTarget; 2],
    identity_focus: FocusTarget,
    ports: Vec<FocusTarget>,
    channel_focus: [FocusTarget; 2],
    mode_focus: [FocusTarget; 2],
    page_focus: [FocusTarget; 2],
    chart: AnchoredControl,
    range: FocusTarget,
    alert: FocusTarget,
    adoption: [FocusTarget; 2],
    error: Option<String>,
    adoption_error: Option<String>,
    pub(super) report: ReportView,
}

impl ComparisonView
{
    pub(super) fn new(scroll: &ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            original: [Value::Null, Value::Null],
            channel: [0, 0],
            order: Vec::new(),
            show_identity: false,
            show_conditions: false,
            page: Value::Null,
            trace: Vec::new(),
            slot_focus: [82, 83].map(|index| FocusTarget::new(index, window, cx)),
            identity_focus: FocusTarget::new(84, window, cx),
            ports: (85..97).map(|index| FocusTarget::new(index, window, cx)).collect(),
            channel_focus: [97, 98].map(|index| FocusTarget::new(index, window, cx)),
            mode_focus: [99, 100].map(|index| FocusTarget::new(index, window, cx)),
            range: FocusTarget::new(103, window, cx),
            page_focus: [104, 105].map(|index| FocusTarget::new(index, window, cx)),
            chart: AnchoredControl::new(106, scroll, window, cx),
            adoption: [107, 108].map(|index| FocusTarget::new(index, window, cx)),
            alert: FocusTarget::new(109, window, cx),
            error: None,
            adoption_error: None,
            report: ReportView::new(cx),
        }
    }

    /// @brief 새 원본은 비어 있는 슬롯에 지정할 수 있게 하고 고정한 A와 B는 그대로 둔다.
    pub(super) fn entry_handle(&self, pending: &Value) -> Option<FocusHandle>
    {
        if pending.is_object()
        {
            let slot = self.original.iter().position(Value::is_null).unwrap_or(0);
            return Some(self.slot_focus[slot].handle());
        }
        if self.page.is_object()
        {
            return Some(self.output_handle());
        }
        None
    }

    /// @brief 같은 고정 원본의 재선택은 채널, 포트 순열과 조회한 페이지를 유지한다.
    fn capture(&mut self, slot: usize, detail: Value)
    {
        if same_result(&self.original[slot], &detail) && self.original[slot]["record_ref"] == detail["record_ref"]
        {
            return;
        }
        self.original[slot] = detail;
        self.channel = [0, 0];
        self.clear();
        let [left, right] = self.original.each_ref().map(|source| array(&source["descriptor"]["port_ids"]));
        self.order = controls::port_order(left, right);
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
        self.adoption_error = None;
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
        self.adoption_error = None;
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
                project.compare_result_plot(&a, &b, ComplexComparison
                {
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
}

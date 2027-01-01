//! @brief 측정 기록 목록, 고정 비교와 이력에서 선택한 원본으로 초점을 복원한다.

use super::{FIELDS_PER_PAGE, GROUPS, MeasurementView, RECORDS_PER_PAGE, Workspace, array, status};
use crate::result_view::workbench::command;
use crate::workspace::{FocusTarget, control, named_control, section_title};
use gpui::{AccessibleAction, Context, Div, FocusHandle, Stateful, Window, div, prelude::*, rgb};
use serde_json::Value;
use std::rc::Rc;
use uuid::Uuid;

pub(super) struct Navigation
{
    records: [FocusTarget; RECORDS_PER_PAGE],
    pages: [FocusTarget; 2],
    fields: [FocusTarget; 2],
    groups: Vec<FocusTarget>,
    capture: [FocusTarget; 2],
    pub(super) align: [FocusTarget; 2],
    pub(super) alignment_history: ReturnTarget,
    pub(super) reports: Vec<FocusTarget>,
    pub(super) attachments: Vec<FocusTarget>,
}

pub(super) struct ReturnTarget
{
    reference: Value,
    target: FocusTarget,
}

impl ReturnTarget
{
    /// @brief 목록 순서가 바뀌더라도 같은 생성 개정과 해시의 버튼에만 초점을 붙인다.
    pub(super) fn attach(&self, reference: &Value, button: Stateful<Div>) -> Div
    {
        if self.reference == *reference
        {
            return self.target.track(button);
        }
        div().min_w_0().child(button)
    }

    pub(super) fn remember(&mut self, reference: &Value) -> FocusHandle
    {
        self.reference = reference.clone();
        self.target.handle()
    }
}

impl Navigation
{
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let mut target = |index| FocusTarget::new(index, window, cx);
        Self
        {
            records: std::array::from_fn(|index| target(40 + index as isize)),
            pages: [44, 45].map(&mut target),
            fields: [60, 61].map(&mut target),
            groups: (0..GROUPS.len()).map(|index| target(52 + index as isize)).collect(),
            capture: [62, 63].map(&mut target),
            align: [48, 61].map(&mut target),
            alignment_history: ReturnTarget { reference: Value::Null, target: target(100) },
            reports: Vec::new(),
            attachments: Vec::new(),
        }
    }
}

impl crate::result_view::ResultView
{
    /// @brief 각 보고서와 첨부 원문을 Tab 및 접근성 초점으로 드러낸다.
    pub(crate) fn prepare_comparison_history(&mut self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        if self.tab == crate::result_view::Tab::Measurement
        {
            let count = array(&self.measurement.page["comparisons"]).len();
            let reports = &mut self.measurement.navigation.reports;
            reports.truncate(count);
            for index in reports.len()..count
            {
                reports.push(FocusTarget::new(125 + index as isize, window, cx));
            }
            let count = array(&self.measurement.detail["record"]["attachments"]).len();
            let attachments = &mut self.measurement.navigation.attachments;
            attachments.truncate(count);
            for index in attachments.len()..count
            {
                attachments.push(FocusTarget::new(67 + index as isize, window, cx));
            }
        }
    }
}

/// @brief 접근성 명령도 포인터 및 키보드와 같은 검토와 초점 복귀를 거친다.
pub(super) fn trigger(
    button: Stateful<Div>, cx: &mut Context<Workspace>,
    invoke: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) -> Stateful<Div>
{
    let activate = Rc::new(cx.listener(move |workspace, _: &(), window, cx| invoke(workspace, window, cx)));
    let click = activate.clone();
    button.on_click(move |_, window, cx| click(&(), window, cx))
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| activate(&(), window, cx))
}

pub(super) fn selected(button: Stateful<Div>, title: &str, active: bool) -> Stateful<Div>
{
    button.when(active, |button| button.aria_label(format!("{title} · 선택됨"))
        .bg(rgb(0xe5eefc)).border_color(rgb(0x1464ce)))
}

impl MeasurementView
{
    pub(in crate::result_view) fn entry_handle(&self) -> Option<FocusHandle>
    {
        if self.editor.is_some()
        {
            return None;
        }
        if let Some(target) = self.alignment.entry_handle()
        {
            return Some(target);
        }
        let rows = array(&self.page["items"]);
        let selected = rows.iter().position(|row| row["record_ref"] == self.selection).unwrap_or(0);
        (!rows.is_empty()).then(|| self.navigation.records[selected].handle())
    }

    /// @brief 시료 기록의 제출 조건과 자료 해시를 실제 측정의 합격 판정과 구분한다.
    pub(in crate::result_view) fn properties(&self) -> Div
    {
        if let Some(draft) = &self.editor
        {
            return draft.properties();
        }
        if let Some(panel) = self.alignment.properties()
        {
            return panel;
        }
        let panel = div().min_w_0().flex().flex_col().p_2().gap_2().child(section_title("측정 조건"));
        if self.detail.is_null()
        {
            return panel.child(status("measurement-select-record", "시료와 교정 기록을 선택하십시오.".to_owned()));
        }
        let summary = &self.detail["summary"];
        let rows = [("specimen", "시료"), ("calibration", "교정"), ("reference_planes", "기준면"), ("uncertainty", "불확도")];
        panel.children(rows.into_iter().map(|(key, label)|
        {
            let value = summary[key].as_str().unwrap_or("미정");
            status(format!("measurement-selected-{key}"), format!("{label} · {value}"))
        }))
            .child(status("measurement-selected-proof", format!("기록 SHA-256 {}", self.selection["sha256"].as_str().unwrap_or("미정"))))
            .child(status("measurement-acceptance", "실측 일치 판정 보류 · 불확도 전파 미수행".to_owned())
                .p_2().bg(rgb(0xfff6e6)).text_color(rgb(0x85450b)))
    }

    pub(super) fn list(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = div().flex().flex_col().gap_1();
        let Some(revision_id) = self.page["revision_id"].as_str() else
        {
            return panel;
        };
        let rows = array(&self.page["items"]);
        let selected_revision = if self.page["revision_id"] == self.page["current_revision_id"]
        {
            "현재 개정"
        }
        else
        {
            "과거 개정"
        };
        let offset = self.page["offset"].as_u64().unwrap_or_default() as usize;
        let total = self.page["total"].as_u64().unwrap_or_default();
        panel = panel.child(status("measurement-context-revision", format!("{selected_revision} {revision_id}")));
        if total == 0
        {
            return panel.child(status("measurement-empty", "선택한 개정에 시료·교정 기록이 없습니다.".to_owned()));
        }
        let mut buttons = div().flex().flex_wrap().gap_2();
        for (index, row) in rows.iter().enumerate()
        {
            let state = if row["is_latest"] == true
            {
                "이 개정의 최신 기록"
            }
            else
            {
                "이전 기록"
            };
            let name = row["name"].as_str().unwrap_or("이름 미정");
            let title = format!("{name} · {state}");
            let reference = row["record_ref"].clone();
            let button = named_control(format!("measurement-record-{index}"), title.clone(), 40 + index as isize);
            let button = selected(button, &title, self.selection == reference);
            buttons = buttons.child(self.navigation.records[index].track(command(button, cx, move |view, project|
            {
                view.measurement.select(project, reference.clone());
                Some(view.measurement.navigation.records[index].handle())
            })));
        }
        let revision = Uuid::parse_str(revision_id).ok();
        let previous = (offset > 0).then(|| offset.saturating_sub(RECORDS_PER_PAGE));
        let next = self.page["next_offset"].as_u64().map(|value| value as usize);
        let pages = [("measurement-previous-records", "이전 기록 목록", previous), ("measurement-next-records", "다음 기록 목록", next)];
        let mut bar = div().flex().flex_wrap().items_center().gap_2().child(status("measurement-list-page",
            format!("기록 {}~{}번 · 총 {total}건", offset + 1, offset + rows.len())));
        for (index, (id, title, start)) in pages.into_iter().enumerate()
        {
            if let (Some(start), Some(revision)) = (start, revision)
            {
                let button = control(id, title, 44 + index as isize);
                bar = bar.child(self.navigation.pages[index].track(command(button, cx, move |view, project|
                {
                    let records = &mut view.measurement;
                    records.read_page(project, revision, start);
                    let edge = start == 0 || records.page["next_offset"].is_null();
                    let next = if edge
                    {
                        usize::from(start == 0)
                    }
                    else
                    {
                        index
                    };
                    Some(records.navigation.pages[next].handle())
                })));
            }
        }
        panel.child(buttons).child(bar)
    }

    pub(super) fn groups(&self, cx: &mut Context<Workspace>) -> Div
    {
        let generation = self.record_generation;
        let mut row = div().id("measurement-field-groups").flex().flex_wrap().gap_1();
        for (index, &(_, id, title)) in GROUPS.iter().enumerate()
        {
            let button = selected(control(id, title, 52 + index as isize), title, self.group == index);
            row = row.child(self.navigation.groups[index].track(command(button, cx, move |view, _|
            {
                if view.tab != crate::result_view::Tab::Measurement || view.measurement.record_generation != generation
                {
                    return None;
                }
                view.measurement.group = index;
                view.measurement.attachment_check = None;
                view.measurement.field_offset = 0;
                Some(view.measurement.navigation.groups[index].handle())
            })));
        }
        div().child(row)
    }

    pub(super) fn capture_buttons(&self, cx: &mut Context<Workspace>) -> Div
    {
        let slots = [("measurement-compare-a", "측정 기록을 기준 A로 지정"), ("measurement-compare-b", "측정 기록을 비교 B로 지정")];
        let mut row = div().flex().flex_wrap().gap_2();
        for (index, (id, title)) in slots.into_iter().enumerate()
        {
            let generation = self.record_generation;
            let record = self.detail["record_ref"].clone();
            let button = control(id, title, 62 + index as isize);
            row = row.child(self.navigation.capture[index].track(trigger(button, cx, move |workspace, window, cx|
            {
                let scroll = workspace.scroll.clone();
                let target = workspace.update_results(|view, _|
                {
                    if view.tab != crate::result_view::Tab::Measurement || view.measurement.record_generation != generation
                        || view.measurement.detail["record_ref"] != record
                    {
                        return None;
                    }
                    view.comparison.capture_record(index, &view.measurement.detail);
                    let target = &view.measurement.navigation.capture[index];
                    // 첫 지정으로 목록 위에 비교 요약이 생기면 초점이 그대로여도 새 위치를 확인한다.
                    target.reveal_after_layout(&scroll);
                    Some(target.handle())
                }).flatten();
                if let Some(target) = target
                {
                    target.focus(window, cx);
                    cx.notify();
                }
            })));
        }
        row
    }

    pub(super) fn field_pages(&self, end: usize, total: usize, cx: &mut Context<Workspace>) -> Div
    {
        let options = [("measurement-previous-fields", "이전 조건", self.field_offset > 0),
            ("measurement-next-fields", "다음 조건", end < total)];
        let mut row = div().flex().flex_wrap().gap_2();
        for (index, (id, title, available)) in options.into_iter().enumerate()
        {
            if available
            {
                let button = control(id, title, 60 + index as isize);
                row = row.child(self.navigation.fields[index].track(command(button, cx, move |view, _|
                {
                    let records = &mut view.measurement;
                    records.field_offset = if index == 0
                    {
                        records.field_offset.saturating_sub(FIELDS_PER_PAGE)
                    }
                    else
                    {
                        end
                    };
                    let edge = records.field_offset == 0 || records.field_offset + FIELDS_PER_PAGE >= total;
                    let next = if edge
                    {
                        usize::from(records.field_offset == 0)
                    }
                    else
                    {
                        index
                    };
                    Some(records.navigation.fields[next].handle())
                })));
            }
        }
        row
    }
}

//! @brief 선택한 목표 지표의 미리보기와 전체 표본을 구별하고 현재 페이지에 초점을 유지한다.

use super::{PAGE_SIZE, recovery::Request, TargetAssessmentView, Workspace, array, command, control, estimated_span, frequency_unit,
    metric, named_control, number, sample_cells, status, table_with_spans};
use gpui::{Context, Div, FocusHandle, Role, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::{Project, TargetAssessmentQuery};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Destination
{
    Range,
    Previous,
    Next,
}

/// @brief 첫 페이지와 마지막 페이지에서는 반대 방향으로, 단일 페이지에서는 범위로 이동한다.
pub(super) fn destination(page: &Value, forward: bool) -> Destination
{
    let previous = number(&page["offset"]) > 0;
    let next = page["next_offset"].is_number();
    if next && (forward || !previous)
    {
        return Destination::Next;
    }
    if previous
    {
        return Destination::Previous;
    }
    Destination::Range
}

impl TargetAssessmentView
{
    /// @brief 요청한 지표와 페이지를 확인하고 실패하면 탐색 방향까지 보관한다.
    pub(super) fn load_page(&mut self, project: &Project, source: &Value, offset: usize, forward: bool) -> FocusHandle
    {
        let Some(id) = self.selected.filter(|_| self.summary.is_object()) else
        {
            return self.focus_after_read();
        };
        let query = TargetAssessmentQuery::Points { criterion: self.criterion, offset, limit: PAGE_SIZE };
        match project.read_pinned_target_assessment(&source["source"], &source["pin"], id, query)
        {
            Ok(page) =>
            {
                self.controls.replace_samples();
                self.page = page;
                self.error = None;
            }
            Err(error) =>
            {
                self.reject(id, Request::Samples { offset, forward }, error.to_string());
                return self.failure.handle();
            }
        }
        match destination(&self.page, forward)
        {
            Destination::Range => self.sample_range.handle(),
            Destination::Previous => self.previous.handle(),
            Destination::Next => self.next.handle(),
        }
    }

    /// @brief 같은 지표를 다시 선택하면 현재 페이지를 유지하고 다른 지표는 원래 미리보기부터 연다.
    fn criteria(&self, criteria: &[Value], cx: &mut Context<Workspace>) -> Div
    {
        let request = self.controls.samples;
        div().flex().flex_wrap().gap_2().children(criteria.iter().enumerate().map(|(index, row)|
        {
            let title = metric(&row["metric"]);
            let button = named_control(format!("target-assessment-select-criterion-{index}"),
                title.to_owned(), 62).when(index == self.criterion, |button|
                {
                    button.aria_label(format!("{title} · 선택됨")).bg(rgb(0xe7f1ff)).border_color(rgb(0x1464ce))
                });
            command(button, cx, move |view, _|
            {
                let assessment = &mut view.target_assessment;
                if !assessment.readable(view.tab) || assessment.controls.samples != request
                {
                    return None;
                }
                if assessment.criterion != index
                {
                    assessment.controls.replace_samples();
                    assessment.criterion = index;
                    assessment.page = Value::Null;
                    assessment.error = None;
                }
                Some(assessment.sample_range.handle())
            })
        }))
    }

    fn pages(&self, offset: usize, total: usize, cx: &mut Context<Workspace>) -> Div
    {
        let request = self.controls.samples;
        let load = move |start, forward|
        {
            move |view: &mut super::super::ResultView, project: &Project|
            {
                let assessment = &mut view.target_assessment;
                if !assessment.readable(view.tab) || assessment.controls.samples != request
                {
                    return None;
                }
                Some(assessment.load_page(project, &view.detail, start, forward))
            }
        };
        let mut row = div().flex().flex_wrap().gap_2();
        if self.page.is_null() && total > 0
        {
            let button = control("target-assessment-all", "전체 표본 보기", 83);
            row = row.child(self.all_samples.track(command(button, cx, load(0, true))));
        }
        if offset > 0
        {
            let button = control("target-assessment-prev", "이전 목표 표본", 84);
            row = row.child(self.previous.track(command(button, cx, load(offset.saturating_sub(PAGE_SIZE), false))));
        }
        if let Some(next) = self.page["next_offset"].as_u64()
        {
            let button = control("target-assessment-next", "다음 목표 표본", 85);
            row = row.child(self.next.track(command(button, cx, load(next as usize, true))));
        }
        row
    }

    /// @brief 행 번호와 표본 수는 코어가 반환한 전체 배열의 위치를 따른다.
    pub(super) fn sample_table(&self, report: &Value, cx: &mut Context<Workspace>) -> Div
    {
        let criteria = array(&report["criteria"]);
        let Some(criterion) = criteria.get(self.criterion) else
        {
            return div().child(status("target-assessment-no-criteria", "저장된 판정 기준이 없습니다.".to_owned()));
        };
        let (label, points, offset, total) = if self.page.is_null()
        {
            ("저장된 미리보기", array(&criterion["points_preview"]), 0, number(&criterion["point_count"]))
        }
        else
        {
            ("저장된 표본", array(&self.page["points"]), number(&self.page["offset"]), number(&self.page["total"]))
        };
        let (scale, unit) = frequency_unit(&report["frequency_max_hz"]);
        let rows = points.iter().enumerate().map(|(index, point)|
        {
            (format!("target-assessment-point-{}", offset + index),
                sample_cells(point, scale, unit, &criterion["limit"]["unit"]))
        }).collect();
        let start = if points.is_empty()
        {
            0
        }
        else
        {
            offset + 1
        };
        let description = format!("{label} {start}~{}번 · 총 {total}건", offset + points.len());
        let range = status("target-assessment-sample-range", description.clone())
            .role(Role::Group).aria_label(description).border_2().border_color(gpui::rgba(0))
            .focus(|style| style.border_color(rgb(0x1464ce)));
        div().flex().flex_col().gap_2().min_w_0().child(self.criteria(criteria, cx))
            .when_some(estimated_span(criterion, scale, unit), |panel, message|
            {
                panel.child(status("target-assessment-sampled-span", message))
            })
            .child(self.sample_range.track(range))
            .child(self.pages(offset, total, cx))
            .child(table_with_spans("target-assessment-samples", "실제 목표 표본",
                &["주파수", "값", "판정", "이유"], &[2, 2, 2, 4], rows))
    }
}

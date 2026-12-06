//! @brief 제조 한계의 문제 행과 코어가 기록한 좌표를 2D 설계에서 확인한다.

use super::super::{Workspace, label, rows, section_title, text, uuid};
use super::super::target_constraints::number;
use crate::{board_scene::Coordinate, workspace::{named_control, named_control_frame}};
use gpui::{Context, Div, FocusHandle, Role, Window, div, prelude::*, rgb};
use serde_json::Value;
use std::collections::BTreeSet;
use uuid::Uuid;

const PAGE: usize = 8;

pub(super) struct Issues
{
    offset: usize,
    selected: Option<String>,
    previous: FocusHandle,
    next: FocusHandle,
    error: Option<String>,
}

impl Issues
{
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self { offset: 0, selected: None, previous: cx.focus_handle().tab_index(89).tab_stop(true),
            next: cx.focus_handle().tab_index(90).tab_stop(true), error: None }
    }

    pub(super) fn reset(&mut self)
    {
        self.offset = 0;
        self.selected = None;
        self.error = None;
    }

    pub(super) fn render(&self, report: &Value, key: &str, cx: &mut Context<Workspace>) -> Div
    {
        let counts = &report["rule_counts"][key];
        let count = |key| counts[key].as_u64().unwrap_or_default();
        let passed = count("passed");
        let failed = count("failed");
        let unknown = count("not_evaluated");
        let mut panel = div().flex().flex_col().gap_1()
            .child(label("manufacturing-limit-check-counts", format!("만족 {passed} · 위반 {failed} · 미평가 {unknown}")));

        let problems = issues_for(report, key);
        if problems.is_empty()
        {
            if failed + unknown > 0
            {
                return panel.child(label("manufacturing-check-issues-omitted", "표시할 문제 비교 행이 없습니다.".to_owned()));
            }
            let row = rows(&report["checks"]).iter().find(|row| row["rule"] == key);
            return panel.when_some(row, |panel, row| panel.child(detail(row, None, report, cx)));
        }

        let count = problems.len();
        let end = (self.offset + PAGE).min(count);
        let page = &problems[self.offset..end];
        let selected = self.selected.as_deref().and_then(|id| page.iter().find(|row| row["id"] == id).copied())
            .unwrap_or(page[0]);
        let controls = div().flex().flex_wrap().gap_2()
            .when(self.offset > 0, |panel| panel.child(named_control("manufacturing-check-issue-previous", "이전 문제", 89)
                .track_focus(&self.previous)
                .on_click(cx.listener(move |view, _, window, cx| view.page_manufacturing_issues(count, true, window, cx)))))
            .when(end < count, |panel| panel.child(named_control("manufacturing-check-issue-next", "다음 문제", 90)
                .track_focus(&self.next)
                .on_click(cx.listener(move |view, _, window, cx| view.page_manufacturing_issues(count, false, window, cx)))));
        let list = div().id("manufacturing-check-issues").accessibility_id("manufacturing-check-issues").role(Role::Group)
            .aria_label("선택 제조 한계의 문제").flex().flex_col().gap_1().children(page.iter().enumerate().map(|(index, row)| {
                let id = text(&row["id"]).to_owned();
                let status = if row["status"] == "failed" { "위반" } else { "미평가" };
                let title = rows(&row["object_ids"]).iter().filter_map(|id| {
                    report["conductor_labels"][id.as_str()?].as_str()
                }).collect::<Vec<_>>().join(" / ");
                let title = if title.is_empty() { "규칙 전체".to_owned() } else { title };
                let comparison = format!("{status} · {}", comparison(row));
                let active = row["id"] == selected["id"];
                named_control_frame(format!("manufacturing-check-issue-{id}"), format!("{title} · {comparison}"), 91 + index as isize)
                    .flex().flex_col().gap_1().child(title).child(comparison)
                    .aria_selected(active).when(active, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, _, cx| view.select_manufacturing_issue(&id, cx)))
            }));

        panel = panel.child(section_title("문제 행"))
            .child(label("manufacturing-check-issue-count", format!("표시 문제 {}~{end} / {count}개", self.offset + 1)))
            .child(controls).child(list);
        panel.child(detail(selected, uuid(&report["revision_id"]), report, cx))
            .when_some(self.error.as_ref(), |panel, error| panel.child(div().id("manufacturing-check-location-error")
                .accessibility_id("manufacturing-check-location-error").role(Role::Alert).aria_label(error.clone()).child(error.clone())))
    }
}

fn issues_for<'a>(report: &'a Value, key: &str) -> Vec<&'a Value>
{
    let mut seen = BTreeSet::new();
    let mut issues: Vec<_> = rows(&report["issues"]).iter().chain(rows(&report["checks"])).filter(|row| {
        row["rule"] == key && matches!(row["status"].as_str(), Some("failed" | "not_evaluated"))
            && row["id"].as_str().is_some_and(|id| seen.insert(id))
    }).collect();
    issues.sort_by_key(|row| row["status"] != "failed");
    issues
}

fn comparison(row: &Value) -> String
{
    let unit = match text(&row["unit"])
    {
        "1" | "미정" => "",
        unit => unit,
    };
    format!("측정값 {} · 한계 {}", number(&row["measured"], unit).trim_end(), number(&row["limit"], unit).trim_end())
}

fn location(row: &Value) -> Option<Coordinate>
{
    let [x, y] = rows(&row["location_mm"]) else
    {
        return None;
    };
    let point = [x.as_f64()?, y.as_f64()?];
    point.iter().all(|value| value.is_finite()).then_some(point)
}

fn detail(row: &Value, revision: Option<Uuid>, report: &Value, cx: &mut Context<Workspace>) -> Div
{
    let point = location(row);
    div().flex().flex_col().gap_1().child(label("manufacturing-limit-comparison", comparison(row)))
        .child(label("manufacturing-limit-check-message", text(&row["message"]).to_owned()))
        .children(rows(&row["field_paths"]).iter().enumerate().filter_map(|(index, path)| {
            Some(label(format!("manufacturing-limit-check-path-{index}"), path.as_str()?.to_owned()))
        }))
        .when_some(point, |panel, [x, y]| {
            panel.child(label("manufacturing-check-point", format!("검사 위치 · X {x:.4} mm · Y {y:.4} mm")))
        })
        .when_some(revision, |panel, revision| panel.child(div().flex().flex_wrap().gap_2()
            .children(rows(&row["object_ids"]).iter().enumerate().filter_map(|(index, raw)| {
                let id = uuid(raw)?;
                let key = raw.as_str()?;
                let name = report["conductor_labels"][key].as_str()?;
                Some(named_control(format!("manufacturing-check-locate-{id}"), format!("{name} 위치"), 101 + index as isize)
                    .aria_label(format!("{name} · 2D 설계에서 찾기 · {id}"))
                    .on_click(cx.listener(move |view, _, window, cx| view.locate_manufacturing_issue(revision, id, point, window, cx))))
            }))))
}

impl Workspace
{
    fn select_manufacturing_issue(&mut self, id: &str, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.manufacturing.as_mut())
        {
            view.issues.selected = Some(id.to_owned());
            view.issues.error = None;
            cx.notify();
        }
    }

    fn page_manufacturing_issues(&mut self, count: usize, backwards: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.manufacturing.as_mut())
        {
            let issues = &mut view.issues;
            if backwards
            {
                issues.offset = issues.offset.saturating_sub(PAGE);
            }
            else if issues.offset + PAGE < count
            {
                issues.offset += PAGE;
            }
            issues.selected = None;
            issues.error = None;
            if issues.offset == 0
            {
                issues.next.focus(window, cx);
            }
            else if issues.offset + PAGE >= count
            {
                issues.previous.focus(window, cx);
            }
            cx.notify();
        }
    }

    fn locate_manufacturing_issue(&mut self, revision: Uuid, id: Uuid, point: Option<Coordinate>, window: &mut Window, cx: &mut Context<Self>)
    {
        let error = self.locate_checked_conductor(revision, id, window, cx);
        if error.is_none()
        {
            self.board_edit.mark_checked_location(revision, id, point);
        }
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.manufacturing.as_mut())
        {
            if error.is_some()
            {
                self.scroll.scroll_to_bottom();
            }
            view.issues.error = error;
            cx.notify();
        }
    }
}

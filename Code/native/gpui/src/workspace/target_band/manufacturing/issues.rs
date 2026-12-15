//! @brief 제조 한계의 문제 행과 코어가 기록한 좌표를 2D 설계에서 확인한다.

use super::super::{Workspace, label, rows, section_title, text, uuid};
use super::super::target_constraints::number;
use super::super::rule_results::check_location;
use crate::workspace::{named_control, named_control_frame};
use gpui::{Context, Div, FocusHandle, Role, Window, div, prelude::*, rgb};
use serde_json::Value;
use uuid::Uuid;

mod page;
mod width;
use page::ProblemPage;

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

    /// @brief 과거 문제도 원문에서 탐색하되 현재 기판에 위치를 표시하지 않는다.
    pub(super) fn render(&self, report: &Value, key: &str, current: bool, cx: &mut Context<Workspace>) -> Div
    {
        let counts = &report["rule_counts"][key];
        let count = |key| counts[key].as_u64().unwrap_or_default();
        let passed = count("passed");
        let failed = count("failed");
        let unknown = count("not_evaluated");
        let inactive = count("not_applicable");
        let mut panel = div().flex().flex_col().gap_1()
            .child(label("manufacturing-limit-check-counts",
                format!("만족 {passed} · 위반 {failed} · 미평가 {unknown} · 적용 안 함 {inactive}")));

        let Some(problems) = ProblemPage::read(report, key, self.offset, self.selected.as_deref()) else
        {
            if failed + unknown > 0
            {
                return panel.child(label("manufacturing-check-issues-omitted", "표시할 문제 비교 행이 없습니다.".to_owned()));
            }
            if key == "minimum_width"
            {
                if let Some((row, name)) = width::narrowest(report, passed)
                {
                    return panel.child(label("manufacturing-narrowest-width", format!("검사한 도체 중 최소 폭 · {name}")))
                        .child(detail(row, false, report, cx));
                }
            }
            let row = rows(&report["checks"]).iter().find(|row| row["rule"] == key);
            return panel.when_some(row, |panel, row| panel.child(detail(row, false, report, cx)));
        };

        let count = problems.count;
        let start = problems.start;
        let end = start + problems.rows.len();
        let selected = problems.selected;
        let previous_id = text(&selected["id"]).to_owned();
        let next_id = previous_id.clone();
        let controls = div().flex().flex_wrap().gap_2()
            .when(start > 0, |panel| panel.child(named_control("manufacturing-check-issue-previous", "이전 문제", 89)
                .track_focus(&self.previous)
                .on_click(cx.listener(move |view, _, window, cx| view.page_manufacturing_issues(&previous_id, true, window, cx)))))
            .when(end < count, |panel| panel.child(named_control("manufacturing-check-issue-next", "다음 문제", 90)
                .track_focus(&self.next)
                .on_click(cx.listener(move |view, _, window, cx| view.page_manufacturing_issues(&next_id, false, window, cx)))));
        let list = div().id("manufacturing-check-issues").accessibility_id("manufacturing-check-issues").role(Role::Group)
            .aria_label("선택 제조 한계의 문제").flex().flex_col().gap_1().children(problems.rows.iter().enumerate().map(|(index, row)|
            {
                let id = text(&row["id"]).to_owned();
                let status = if row["status"] == "failed"
                {
                    "위반"
                }
                else
                {
                    "미평가"
                };
                let title = rows(&row["object_ids"]).iter().filter_map(|id|
                {
                    report["conductor_labels"][id.as_str()?].as_str()
                }).collect::<Vec<_>>().join(" · ");
                let title = if title.is_empty()
                {
                    "규칙 전체".to_owned()
                }
                else
                {
                    title
                };
                let comparison = format!("{status} · {}", comparison(row));
                let active = row["id"] == selected["id"];
                let caption = if active
                {
                    format!("{title} · {comparison} · 선택됨")
                }
                else
                {
                    format!("{title} · {comparison}")
                };
                named_control_frame(format!("manufacturing-check-issue-{id}"), caption, 91 + index as isize)
                    .flex().flex_col().gap_1().child(title).child(comparison)
                    .when(active, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, _, cx| view.select_manufacturing_issue(&id, cx)))
            }));

        panel = panel.child(section_title("문제 행"))
            .child(label("manufacturing-check-issue-count", format!("표시 문제 {}~{end}번 · 총 {count}개", start + 1)))
            .child(controls).child(list);
        panel.child(detail(selected, current, report, cx))
            .when_some(self.error.as_ref(), |panel, error| panel.child(div().id("manufacturing-check-location-error")
                .accessibility_id("manufacturing-check-location-error").role(Role::Alert).aria_label(error.clone()).child(error.clone())))
    }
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

/// @brief 위치가 미정이면 검사점을 만들지 않고 도체 선택만 허용한다.
fn detail(row: &Value, current: bool, report: &Value, cx: &mut Context<Workspace>) -> Div
{
    let point = check_location(row);
    div().flex().flex_col().gap_1().child(label("manufacturing-limit-comparison", comparison(row)))
        .child(label("manufacturing-limit-check-message", text(&row["message"]).to_owned()))
        .children(rows(&row["field_paths"]).iter().enumerate().filter_map(|(index, path)| {
            Some(label(format!("manufacturing-limit-check-path-{index}"), path.as_str()?.to_owned()))
        }))
        .when_some(point, |panel, [x, y]| {
            panel.child(label("manufacturing-check-point", format!("검사 위치 · X {x:.4} mm · Y {y:.4} mm")))
        })
        .when(current, |panel| panel.child(div().flex().flex_wrap().gap_2()
            .children(rows(&row["object_ids"]).iter().enumerate().filter_map(|(index, raw)| {
                let issue = row["id"].as_str()?.to_owned();
                let id = uuid(raw)?;
                let key = raw.as_str()?;
                let name = report["conductor_labels"][key].as_str()?;
                Some(named_control(format!("manufacturing-check-locate-{id}"), format!("{name} 위치"), 101 + index as isize)
                    .aria_label(format!("{name} · 2D 설계에서 찾기 · {id}"))
                    .on_click(cx.listener(move |view, _, window, cx| view.locate_manufacturing_issue(&issue, id, window, cx))))
            }))))
}

impl Workspace
{
    /// @brief 현재 표시한 검사와 선택한 한계에 속하는 문제만 찾는다.
    fn manufacturing_page(&self, current_only: bool) -> Option<ProblemPage<'_>>
    {
        let view = self.target_band.as_ref()?.manufacturing.as_ref()?;
        if view.draft.is_some() || view.unit.is_some()
        {
            return None;
        }
        let report = if current_only
        {
            let clean = !view.editing() && self.project.head() == self.project.saved_revision();
            view.verification.current(view.selected, &view.report["revision_id"], clean)
                .filter(|report| uuid(&report["revision_id"]) == Some(self.project.head()))?
        }
        else
        {
            view.verification.recorded(view.selected)?.0
        };
        ProblemPage::read(report, view.selected_key()?, view.issues.offset, view.issues.selected.as_deref())
    }

    /// @brief 범위나 개정이 바뀌어 현재 페이지에서 사라진 문제는 선택하지 않는다.
    fn select_manufacturing_issue(&mut self, id: &str, cx: &mut Context<Self>)
    {
        if self.manufacturing_page(false).is_some_and(|page| page.rows.iter().any(|row| row["id"] == id))
            && let Some(view) = self.target_band.as_mut().and_then(|band| band.manufacturing.as_mut())
        {
            view.issues.selected = Some(id.to_owned());
            view.issues.error = None;
            cx.notify();
        }
    }

    /// @brief 현재 선택한 행이 그대로인 경우에만 페이지를 이동한다.
    fn page_manufacturing_issues(&mut self, issue: &str, backwards: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(page) = self.manufacturing_page(false).filter(|page| page.selected["id"] == issue) else
        {
            return;
        };
        let (start, count) = (page.start, page.count);
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.manufacturing.as_mut())
        {
            let issues = &mut view.issues;
            if backwards
            {
                issues.offset = start.saturating_sub(PAGE);
            }
            else if start + PAGE < count
            {
                issues.offset = start + PAGE;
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

    /// @brief 코어의 행 ID는 범위와 개정을 포함한다. 선택이 바뀌면 이전 행의 좌표를 사용하지 않는다.
    fn locate_manufacturing_issue(&mut self, issue: &str, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(page) = self.manufacturing_page(true).filter(|page| page.matches(issue, id)) else
        {
            return;
        };
        let point = check_location(page.selected);
        let revision = self.project.saved_revision();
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

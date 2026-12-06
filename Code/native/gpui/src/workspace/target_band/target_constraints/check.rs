//! @brief 기판 한계 검사에서 저장 개정, 비교 수치와 문제 경로를 표시한다.

use super::{BOARD_LIMITS, TargetConstraints, Workspace, control, label, rows, section_title, text, uuid};
use crate::workspace::named_control;
use gpui::{Context, Div, Role, Window, div, prelude::*, px, rgb};
use serde_json::Value;
use std::rc::Rc;
use uuid::Uuid;

fn target_of(report: &Value) -> Option<Uuid>
{
    uuid(&report["scope"]["target_ids"][0])
}

pub(super) fn result_status(status: &Value) -> &'static str
{
    match status.as_str()
    {
        Some("failed") => "위반",
        Some("passed") => "만족",
        Some("not_applicable") => "적용 안 함",
        _ => "미평가",
    }
}

pub(in crate::workspace::target_band) fn number(value: &Value, unit: &str) -> String
{
    let Some(number) = value.as_f64() else
    {
        return "미정".to_owned();
    };
    let decimals = format!("{number:.9}");
    let shown = decimals.trim_end_matches('0').trim_end_matches('.');
    match shown.parse::<f64>()
    {
        Ok(rounded) if rounded == number => format!("{shown} {unit}"),
        Ok(rounded) if rounded != 0.0 => format!("≈{shown} {unit}"),
        _ => format!("{number} {unit}"),
    }
}

fn board_rows(report: &Value) -> impl Iterator<Item = &Value>
{
    BOARD_LIMITS.into_iter().filter_map(|key| {
        rows(&report["checks"]).iter().chain(rows(&report["issues"])).find(|row| row["rule"] == key)
    })
}

impl TargetConstraints
{
    pub(super) fn prior_check(history: &[Rc<Value>], target: Uuid) -> Option<Rc<Value>>
    {
        history.iter().rev().find(|report| target_of(report) == Some(target)).cloned()
    }

    pub(super) fn set_check(&mut self, report: Rc<Value>)
    {
        let selected = board_rows(&report).find(|row| row["status"] == "failed").or_else(|| board_rows(&report).next())
            .and_then(|row| row["id"].as_str()).map(str::to_owned);
        self.selected_check = selected;
        self.check = Some(report);
    }

    pub(super) fn render_check(&self, history: &[Rc<Value>], cx: &mut Context<Workspace>) -> Div
    {
        let Some(report) = &self.check else
        {
            return div().child(label("target-constraints-evaluation", "제약 평가 · 미평가".to_owned()));
        };
        let revision = &report["revision_id"];
        let earlier = revision != &self.report["revision_id"];
        let mut selected = None;
        let table = div().id("target-rule-checks").accessibility_id("target-rule-checks").role(Role::Group)
            .aria_label("기판 한계 검사 결과").flex().flex_wrap().gap_2()
            .children(board_rows(report).enumerate().filter_map(|(index, row)| {
                let id = row["id"].as_str()?.to_owned();
                let title = text(&row["details"]["label"]);
                let active = self.selected_check.as_deref() == Some(id.as_str());
                if active
                {
                    selected = Some(row);
                }
                let status = result_status(&row["status"]);
                let unit = text(&row["unit"]);
                Some(div().flex_1().min_w(px(210.)).flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
                    .child(named_control(format!("target-rule-check-row-{}", text(&row["rule"])), format!("{title} · {status}"), 140 + index as isize)
                        .aria_selected(active)
                        .when(index == 0, |action| action.track_focus(&self.first_check_focus))
                        .when(active, |action| action.bg(rgb(0xdceaf8)))
                        .on_click(cx.listener(move |view, _, _, cx| view.select_target_constraint_check_row(&id, cx))))
                    .child(label(format!("target-rule-check-values-{}", text(&row["rule"])),
                        format!("측정값 {} · 한계 {}", number(&row["measured"], unit), number(&row["limit"], unit)))))
            }));
        let counts = &report["counts"];
        let old = if earlier { "이전 검사 개정" } else { "검사 개정" };
        div().w_full().flex().flex_col().gap_2()
            .child(section_title("기판 한계 검사 결과"))
            .child(label("target-rule-check-revision", format!("{old} {}", text(revision))))
            .child(label("target-rule-check-counts", format!("검사 범위 전체 · 위반 {} · 미평가 {}", counts["failed"], counts["not_evaluated"])))
            .when(earlier, |panel| panel.child(label("target-rule-check-stale", "현재 저장 개정의 검사 결과가 필요하면 다시 검사하십시오.".to_owned())))
            .when(report["checks_truncated"] == true || report["issues_truncated"] == true, |panel| {
                panel.child(label("target-rule-check-truncated", "응답 크기 상한으로 전체 검사 행 일부가 생략됐습니다.".to_owned()))
            })
            .child(self.render_check_history(history, cx))
            .when(board_rows(report).next().is_none(), |panel| panel.child(label("target-rule-check-empty",
                "이 목표에 검사할 기판 한계가 없습니다.".to_owned())))
            .child(table)
            .when_some(selected, |panel, row| {
                panel.child(div().id("target-rule-check-detail").accessibility_id("target-rule-check-detail")
                    .role(Role::Group).aria_label("선택한 검사와 문제 경로").flex().flex_col().gap_1()
                    .child(label("target-rule-check-message", text(&row["message"]).to_owned()))
                    .children(rows(&row["field_paths"]).iter().enumerate().filter_map(|(index, path)| {
                        Some(label(format!("target-rule-check-path-{index}"), path.as_str()?.to_owned()))
                    })))
            })
    }

    pub(super) fn render_check_history(&self, history: &[Rc<Value>], cx: &mut Context<Workspace>) -> Div
    {
        let Some(report) = &self.check else
        {
            return div();
        };
        let target = target_of(report);
        let revision = &report["revision_id"];
        let target_history = history.iter().filter(|report| target_of(report) == target).collect::<Vec<_>>();
        let position = target_history.iter().position(|entry| entry["revision_id"] == *revision).unwrap_or_default();
        div().flex().flex_wrap().gap_2()
            .when(position > 0, |panel| panel.child(control("target-rule-check-previous", "이전 검사", 68)
                .track_focus(&self.previous_check_focus)
                .on_click(cx.listener(move |view, _, window, cx| view.select_target_constraint_check(position - 1, window, cx)))))
            .when(position + 1 < target_history.len(), |panel| panel.child(control("target-rule-check-next", "다음 검사", 69)
                .track_focus(&self.next_check_focus)
                .on_click(cx.listener(move |view, _, window, cx| view.select_target_constraint_check(position + 1, window, cx)))))
    }
}

impl Workspace
{
    pub(super) fn run_target_constraint_check(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            if let Some(rules) = &mut band.constraints
            {
                if let (Some(revision), Some(target)) = (uuid(&rules.report["revision_id"]), uuid(&rules.report["target_id"]))
                {
                    match self.project.desktop_check_saved_target_constraints(revision, target)
                    {
                        Ok(report) =>
                        {
                            let report = Rc::new(report);
                            band.rule_checks.retain(|old| target_of(old) != Some(target) || old["revision_id"] != report["revision_id"]);
                            band.rule_checks.push(report.clone());
                            if let Some(parameters) = &rules.parameters
                            {
                                parameters.check_focus.focus(window, cx);
                            }
                            else if board_rows(&report).next().is_some()
                            {
                                rules.first_check_focus.focus(window, cx);
                            }
                            rules.set_check(report);
                            rules.error = None;
                            self.scroll.scroll_to_bottom();
                        }
                        Err(error) => rules.error = Some(error.to_string()),
                    }
                    cx.notify();
                }
            }
        }
    }

    fn select_target_constraint_check(&mut self, position: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            if let Some(rules) = &mut band.constraints
            {
                let target = uuid(&rules.report["target_id"]);
                let history = band.rule_checks.iter().filter(|report| target_of(report) == target).collect::<Vec<_>>();
                if let Some(report) = history.get(position)
                {
                    rules.set_check((*report).clone());
                    if position == 0
                    {
                        rules.next_check_focus.focus(window, cx);
                    }
                    else if position + 1 == history.len()
                    {
                        rules.previous_check_focus.focus(window, cx);
                    }
                    cx.notify();
                }
            }
        }
    }

    fn select_target_constraint_check_row(&mut self, row: &str, cx: &mut Context<Self>)
    {
        if let Some(rules) = self.target_band.as_mut().and_then(|band| band.constraints.as_mut())
        {
            rules.selected_check = Some(row.to_owned());
            cx.notify();
        }
    }
}

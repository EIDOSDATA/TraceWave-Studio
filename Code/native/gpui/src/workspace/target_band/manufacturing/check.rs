//! @brief 저장한 제조 규칙 하나의 범위별 DRC 판정과 비교 수치를 표시한다.

use super::super::{RULE_INCLUSIONS as SCOPES, Workspace, control, label, rows, section_title, text, uuid};
use super::super::target_constraints::number;
use crate::workspace::named_control;
use gpui::{Context, Div, FocusHandle, Role, Window, div, prelude::*, rgb};
use serde_json::Value;
use uuid::Uuid;

pub(super) struct Verification
{
    scope: usize,
    reports: [Option<Value>; SCOPES.len()],
    focus: FocusHandle,
}

impl Verification
{
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self { scope: 0, reports: Default::default(), focus: cx.focus_handle().tab_index(81).tab_stop(true) }
    }

    fn stored_for(&self, selected: Option<Uuid>) -> Option<&Value>
    {
        let report = self.reports[self.scope].as_ref()?;
        let profile = uuid(&report["scope"]["manufacturing_profile_id"])?;
        (Some(profile) == selected).then_some(report)
    }

    pub(super) fn current(&self, selected: Option<Uuid>, saved: &Value, clean: bool) -> Option<&Value>
    {
        self.stored_for(selected).filter(|report| clean && report["revision_id"] == *saved)
    }

    pub(super) fn render(&self, selected: Option<Uuid>, saved: &Value, clean: bool, cx: &mut Context<Workspace>) -> Div
    {
        let choices = SCOPES.into_iter().enumerate().map(|(index, (key, title))| {
            let active = self.scope == index;
            named_control(format!("manufacturing-check-scope-{key}"), title, 77 + index as isize)
                .role(Role::RadioButton).aria_selected(active)
                .when(active, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |view, _, _, cx| view.select_manufacturing_check_scope(index, cx)))
        });
        let panel = div().flex().flex_col().gap_2().child(section_title("제조 검사 범위"))
            .child(div().id("manufacturing-check-scope").accessibility_id("manufacturing-check-scope")
                .role(Role::Group).aria_label("제조 검사 범위").flex().flex_wrap().gap_2().children(choices)
                .when(clean, |panel| panel.child(control("manufacturing-check-run", "기본 DRC 검사", 80)
                    .on_click(cx.listener(|view, _, window, cx| view.check_saved_manufacturing(window, cx))))));
        let Some(report) = self.stored_for(selected) else
        {
            return panel;
        };
        let current = self.current(selected, saved, clean).is_some();
        let title = if current { "검사 개정" } else { "이전 검사 개정" };
        let count = &report["counts"];
        let statistics = &report["statistics"];
        panel.child(div().id("manufacturing-check-report").accessibility_id("manufacturing-check-report")
            .role(Role::Group).aria_label("선택한 제조 규칙의 기본 DRC 결과").track_focus(&self.focus)
            .flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
            .focus(|style| style.border_color(rgb(0x125ca5)))
            .child(label("manufacturing-check-revision", format!("{title} {} · {}", text(&report["revision_id"]), SCOPES[self.scope].1)))
            .child(label("manufacturing-check-counts", format!("만족 {} · 위반 {} · 미평가 {} · 적용 안 함 {}",
                count["passed"], count["failed"], count["not_evaluated"], count["not_applicable"])))
            .child(label("manufacturing-check-coverage", format!("판정 가능 도체 {}개 · 치수 미정 {}개 · 범위에서 제외 {}개",
                statistics["resolved_shapes"], statistics["unresolved_shapes"], statistics["omitted_by_inclusion"])))
            .when(!current, |panel| panel.child(label("manufacturing-check-stale",
                "현재 저장 개정을 검사하면 새 판정이 표시됩니다.".to_owned())))
            .when(report["checks_truncated"] == true || report["issues_truncated"] == true, |panel| panel.child(label("manufacturing-check-truncated",
                "판정 합계는 전체 검사를 반영합니다. 일부 비교 행은 표시 한도를 넘었습니다.".to_owned()))))
    }
}

fn count(row: &Value, key: &str) -> u64
{
    row[key].as_u64().unwrap_or_default()
}

pub(super) fn verdict(report: Option<&Value>, key: &str, initial: &'static str) -> &'static str
{
    let Some(report) = report else
    {
        return initial;
    };
    let counts = &report["rule_counts"][key];
    if count(counts, "failed") > 0
    {
        "위반"
    }
    else if count(counts, "not_evaluated") > 0
    {
        "미평가"
    }
    else if count(counts, "passed") > 0
    {
        "만족"
    }
    else if count(counts, "not_applicable") > 0
    {
        "적용 안 함"
    }
    else
    {
        initial
    }
}

pub(super) fn detail(report: &Value, key: &str) -> Div
{
    let counts = &report["rule_counts"][key];
    let passed = count(counts, "passed");
    let failed = count(counts, "failed");
    let unknown = count(counts, "not_evaluated");
    let panel = div().flex().flex_col().gap_1()
        .child(label("manufacturing-limit-check-counts", format!("만족 {passed} · 위반 {failed} · 미평가 {unknown}")));

    let details = rows(&report["issues"]).iter().chain(rows(&report["checks"])).filter(|row| row["rule"] == key);
    let row = details.clone().find(|row| row["status"] == "failed").or_else(|| details.clone().next());
    panel.when_some(row, |panel, row| {
        let unit = match text(&row["unit"])
        {
            "1" | "미정" => "",
            unit => unit,
        };
        panel.child(label("manufacturing-limit-comparison", format!("측정값 {} · 한계 {}",
            number(&row["measured"], unit).trim_end(), number(&row["limit"], unit).trim_end())))
            .child(label("manufacturing-limit-check-message", text(&row["message"]).to_owned()))
            .children(rows(&row["field_paths"]).iter().enumerate().filter_map(|(index, path)| {
                Some(label(format!("manufacturing-limit-check-path-{index}"), path.as_str()?.to_owned()))
            }))
    })
}

impl Workspace
{
    fn select_manufacturing_check_scope(&mut self, scope: usize, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.manufacturing.as_mut())
        {
            view.verification.scope = scope;
            view.error = None;
            cx.notify();
        }
    }

    fn check_saved_manufacturing(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.manufacturing.as_mut())
        {
            if let (Some(revision), Some(profile)) = (uuid(&view.report["revision_id"]), view.selected)
            {
                let scope = view.verification.scope;
                match self.project.desktop_check_saved_manufacturing(revision, profile, SCOPES[scope].0)
                {
                    Ok(report) =>
                    {
                        view.verification.reports[scope] = Some(report);
                        view.error = None;
                        view.verification.focus.focus(window, cx);
                    }
                    Err(error) => view.error = Some(error.to_string()),
                }
                cx.notify();
            }
        }
    }
}

//! @brief 저장한 제조 규칙 하나의 범위별 DRC 판정과 비교 수치를 표시한다.

use super::super::{RULE_INCLUSIONS as SCOPES, Workspace, control, label, section_title, text, uuid};
use super::super::history::CheckHistory;
use crate::workspace::navigation_control;
use gpui::{Context, Div, FocusHandle, Role, ScrollAnchor, Window, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::Project;
use uuid::Uuid;

/// @brief 한 번에 선택한 규칙·도체 범위의 검사 원문 한 건만 연다.
pub(super) struct Verification
{
    scope: usize,
    history: CheckHistory<Value>,
    focus: FocusHandle,
    previous: FocusHandle,
    next: FocusHandle,
    anchor: ScrollAnchor,
}

impl Verification
{
    /// @brief 최초 진입과 규칙 선택 모두 코어에서 저장된 검사만 읽는다.
    pub(super) fn new(project: &Project, selected: Option<Uuid>, anchor: ScrollAnchor, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            scope: 0,
            history: Self::load(project, selected, 0),
            focus: cx.focus_handle().tab_index(81).tab_stop(true),
            previous: cx.focus_handle().tab_index(81).tab_stop(true),
            next: cx.focus_handle().tab_index(81).tab_stop(true),
            anchor,
        }
    }

    /// @brief 제조 규칙이 없는 프로젝트에서는 검사 목록을 만들지 않는다.
    fn load(project: &Project, selected: Option<Uuid>, scope: usize) -> CheckHistory<Value>
    {
        match selected
        {
            Some(profile) => CheckHistory::manufacturing(project, profile, SCOPES[scope].0),
            None => CheckHistory::empty(Project::desktop_saved_manufacturing_result),
        }
    }

    /// @brief 적용·저장과 범위 전환 후 기존 원문과 한계 자료를 함께 교체한다.
    pub(super) fn refresh(&mut self, project: &Project, selected: Option<Uuid>)
    {
        self.history = Self::load(project, selected, self.scope);
    }

    /// @brief 검사별 비교 수치는 보고서에서, 표시 단위와 출처는 같은 개정의 규칙에서 읽는다.
    pub(super) fn recorded(&self, selected: Option<Uuid>) -> Option<(&Value, &Value)>
    {
        let report = self.history.report.as_ref()?;
        let record = self.history.evidence.as_ref()?;
        let profile = selected?;
        (uuid(&record["id"]) == Some(profile) && uuid(&report["scope"]["manufacturing_profile_id"]) == Some(profile)
            && report["scope"]["inclusion"] == SCOPES[self.scope].0).then_some((report, record))
    }

    /// @brief 과거 검사와 미저장 상태를 현재 판정과 도체 이동에서 제외한다.
    pub(super) fn current(&self, selected: Option<Uuid>, saved: &Value, clean: bool) -> Option<&Value>
    {
        let (report, _) = self.recorded(selected)?;
        (clean && report["revision_id"] == *saved).then_some(report)
    }

    /// @brief 검사하지 않은 상태와 보고서 자체의 미평가 판정을 구분한다.
    pub(super) fn table_status(&self, current: Option<&Value>, key: &str, initial: &'static str) -> &'static str
    {
        if self.history.warning.is_some()
        {
            return "확인 불가";
        }
        if current.is_none() && self.history.report.is_some()
        {
            return "미표시";
        }
        if current.is_none() && initial != "적용 안 함"
        {
            return "검사 전";
        }
        verdict(current, key, initial)
    }

    /// @brief 검사 범위와 이전·다음 버튼을 남기고 선택한 판정을 보여 준다.
    pub(super) fn reveal(&self, window: &mut Window, cx: &mut Context<Workspace>)
    {
        self.anchor.scroll_to(window, cx);
        window.on_next_frame(|window, _| window.refresh());
    }

    /// @brief 검사 범위와 이력 순서를 분리해 손상된 보고서에서도 이전·다음 이동을 유지한다.
    pub(super) fn render(&self, selected: Option<Uuid>, saved: &Value, clean: bool, cx: &mut Context<Workspace>) -> Div
    {
        let choices = SCOPES.into_iter().enumerate().map(|(index, (key, title))|
        {
            navigation_control(format!("manufacturing-check-scope-{key}"), title, 77 + index as isize, self.scope == index)
                .on_click(cx.listener(move |view, _, _, cx| view.select_manufacturing_check_scope(index, cx)))
        });
        let (position, count) = self.history.position();
        let prior = self.history.report_id().unwrap_or_default().to_owned();
        let next = prior.clone();
        let panel = div().flex().flex_col().gap_2().child(section_title("제조 검사 범위"))
            .child(div().id("manufacturing-check-scope").accessibility_id("manufacturing-check-scope")
                .anchor_scroll(Some(self.anchor.clone())).pt_1()
                .role(Role::Group).aria_label("제조 검사 범위").flex().flex_wrap().gap_2().children(choices)
                .when(clean, |panel| panel.child(control("manufacturing-check-run", "기본 DRC 검사", 80)
                    .on_click(cx.listener(|view, _, window, cx| view.check_saved_manufacturing(window, cx)))))
                .when(count > 0, |panel| panel.child(label("manufacturing-check-position",
                    format!("저장된 검사 {}번 · 총 {count}건", position + 1))))
                .when(position > 0, |panel| panel.child(control("manufacturing-check-previous", "이전 검사", 81)
                    .track_focus(&self.previous)
                    .on_click(cx.listener(move |view, _, window, cx| view.select_manufacturing_check(&prior, position - 1, window, cx)))))
                .when(position + 1 < count, |panel| panel.child(control("manufacturing-check-next", "다음 검사", 81)
                    .track_focus(&self.next)
                    .on_click(cx.listener(move |view, _, window, cx| view.select_manufacturing_check(&next, position + 1, window, cx))))))
            .when_some(self.history.warning.as_ref(), |panel, warning|
            {
                panel.child(label("manufacturing-check-warning", warning.clone()).role(Role::Alert)
                    .aria_label(warning.clone()).text_color(rgb(0x942b1b)))
            })
            .when(count == 0 && self.history.warning.is_none(), |panel|
            {
                panel.child(label("manufacturing-check-empty", "이 규칙과 도체 범위에 저장된 검사가 없습니다.".to_owned()))
            });
        let Some((report, _)) = self.recorded(selected) else
        {
            return panel;
        };
        let current = self.current(selected, saved, clean).is_some();
        let title = if current
        {
            "검사 개정"
        }
        else
        {
            "이전 검사 개정"
        };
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
            .when(!current, |panel|
            {
                let message = if clean
                {
                    "이전 검사를 보는 동안 현재 판정과 기판 이동을 숨깁니다. 현재 저장 개정의 검사를 열어 확인하십시오."
                }
                else
                {
                    "미저장 변경이 있습니다. 변경을 저장한 뒤 새 개정을 검사하면 기판으로 이동할 수 있습니다."
                };
                panel.child(label("manufacturing-check-stale", message.to_owned()))
            })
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

impl Workspace
{
    /// @brief 다른 도체 범위로 전환할 때 기존 문제 선택을 지운다.
    fn select_manufacturing_check_scope(&mut self, scope: usize, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.manufacturing.as_mut())
            && !view.editing() && scope < SCOPES.len()
        {
            view.verification.scope = scope;
            view.verification.refresh(&self.project, view.selected);
            view.issues.reset();
            view.error = None;
            cx.notify();
        }
    }

    /// @brief 원문 하나를 선택하고 마지막 경계에서 반대 방향 버튼으로 초점을 옮긴다.
    fn select_manufacturing_check(&mut self, source: &str, position: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.manufacturing.as_mut())
        {
            if view.editing()
            {
                return;
            }
            let check = &mut view.verification;
            let (_, count) = check.history.position();
            if !check.history.move_from(&self.project, source, position)
            {
                return;
            }
            check.reveal(window, cx);
            view.issues.reset();
            view.error = None;
            if position == 0
            {
                check.next.focus(window, cx);
            }
            else if position + 1 == count
            {
                check.previous.focus(window, cx);
            }
            cx.notify();
        }
    }

    /// @brief 코어가 보고서를 저장한 뒤에만 이력에서 새 결과를 연다.
    fn check_saved_manufacturing(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.manufacturing.as_mut())
            && !view.editing() && self.project.head() == self.project.saved_revision()
            && let (Some(revision), Some(profile)) = (uuid(&view.report["revision_id"]), view.selected)
        {
            let scope = view.verification.scope;
            let result = self.project.desktop_check_saved_manufacturing(revision, profile, SCOPES[scope].0);
            view.verification.refresh(&self.project, view.selected);
            view.issues.reset();
            view.error = result.err().map(|error| error.to_string());
            if view.error.is_none() && view.verification.current(view.selected, &view.report["revision_id"], true).is_some()
            {
                view.verification.focus.focus(window, cx);
                view.verification.reveal(window, cx);
            }
            cx.notify();
        }
    }
}

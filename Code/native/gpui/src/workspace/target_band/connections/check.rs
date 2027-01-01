//! @brief 선택한 도체 범위의 현재 검사와 이전 검사 원문을 구별한다.

use super::{Workspace, control, evidence, label, rows, section_title, text, uuid};
use super::super::{RULE_INCLUSIONS as SCOPES, history::CheckHistory};
use crate::workspace::{FocusTarget, navigation_control};
use gpui::{Context, Div, Role, Window, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::Project;

mod archive;

/// @brief 범위를 바꾸거나 저장 개정이 바뀔 때 해당 범위의 목록만 다시 조회한다.
pub(super) struct Verification
{
    scope: usize,
    history: CheckHistory,
    scopes: [FocusTarget; SCOPES.len()],
    run: FocusTarget,
    focus: FocusTarget,
    previous: FocusTarget,
    next: FocusTarget,
    archive: archive::Page,
}

impl Verification
{
    /// @brief 처음 열 때 전체 도체의 저장된 검사부터 확인한다.
    pub(super) fn new(project: &Project, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self
        {
            scope: 0,
            history: CheckHistory::connections(project, SCOPES[0].0),
            scopes: std::array::from_fn(|i| FocusTarget::new(73 + i as isize, window, cx)),
            run: FocusTarget::new(76, window, cx),
            focus: FocusTarget::new(77, window, cx),
            previous: FocusTarget::new(78, window, cx),
            next: FocusTarget::new(79, window, cx),
            archive: archive::Page::new(cx),
        }
    }

    /// @brief 범위에 맞는 이력만 다시 읽고 이전 원문의 페이지 번호를 버린다.
    pub(super) fn refresh(&mut self, project: &Project)
    {
        self.history = CheckHistory::connections(project, SCOPES[self.scope].0);
        self.archive.reset();
    }

    /// @brief 입력이 적용됐지만 저장 전인 경우와 과거 검사에서는 현재 도체 이동을 막는다.
    pub(super) fn current<'a>(&'a self, saved: &Value, clean: bool) -> Option<&'a Value>
    {
        evidence::current(self.history.report.as_ref(), saved, clean)
    }

    /// @brief 현재 규칙에 대한 검사 전, 미평가와 미기록을 구분한다.
    pub(super) fn status(&self, record: &Value, saved: &Value, clean: bool) -> &'static str
    {
        if self.history.warning.is_some()
        {
            return "검사 확인 불가";
        }
        let Some(report) = self.current(saved, clean) else
        {
            return "검사 전";
        };
        evidence::row_for(report, record).map_or("미기록", evidence::status)
    }

    /// @brief 마지막 규칙 삭제 후에도 범위와 이력 탐색은 유지한다.
    pub(super) fn render(&self, saved: &Value, clean: bool, has_rules: bool, cx: &mut Context<Workspace>) -> Div
    {
        let choices = SCOPES.into_iter().enumerate().map(|(index, (key, title))|
        {
            self.scopes[index].track(navigation_control(format!("connection-check-scope-{key}"), title, 73 + index as isize, self.scope == index)
                .on_click(cx.listener(move |view, _, _, cx| view.select_connection_scope(index, cx))))
        });
        let panel = div().flex().flex_col().gap_2().child(section_title("도체 검사 범위"))
            .child(div().id("connection-check-scope").accessibility_id("connection-check-scope")
                .role(Role::Group).aria_label("도체 검사 범위").flex().flex_wrap().gap_2().children(choices)
                .when(clean && has_rules, |panel| panel.child(self.run.track(control("connection-check-run", "실제 연결 검사", 76)
                    .on_click(cx.listener(|view, _, window, cx| view.check_saved_connections(window, cx)))))))
            .child(self.history_controls(cx));
        let Some(report) = &self.history.report else
        {
            return panel;
        };
        let current = self.current(saved, clean).is_some();
        let title = if current
        {
            "검사 개정"
        }
        else
        {
            "이전 검사 개정"
        };
        let counts = &report["counts"];
        let statistics = &report["statistics"];
        let summary = div().id("connection-check-report").accessibility_id("connection-check-report")
            .role(Role::Group).aria_label("기대 연결 검사 결과")
            .flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
            .focus(|style| style.border_color(rgb(0x125ca5)))
            .child(label("connection-check-revision", format!("{title} {} · {}", text(&report["revision_id"]), SCOPES[self.scope].1)))
            .child(label("connection-check-counts", format!("만족 {} · 위반 {} · 미평가 {}", counts["passed"], counts["failed"], counts["not_evaluated"])))
            .child(label("connection-check-shapes", format!("판정 가능 도체 {}개 · 치수 미정 {}개 · 범위에서 제외 {}개",
                statistics["resolved_shapes"], statistics["unresolved_shapes"], statistics["omitted_by_inclusion"])))
            .when(report["checks_truncated"] == true || report["issues_truncated"] == true, |panel|
            {
                panel.child(label("connection-check-truncated", "응답 크기 상한으로 일부 검사 행 또는 문제 행이 생략됐습니다.".to_owned()))
            })
            .when(!current, |panel|
            {
                panel.child(label("connection-check-stale", "검사 당시의 기대와 판정입니다. 현재 설계의 도체 이동은 사용할 수 없습니다.".to_owned()))
                    .child(self.archive.render(report, cx))
            });
        panel.child(self.focus.track(summary))
    }

    /// @brief 손상된 보고서에서 다른 개정으로 이동할 수 있도록 탐색을 별도 표시한다.
    fn history_controls(&self, cx: &mut Context<Workspace>) -> Div
    {
        let (position, count) = self.history.position();
        let prior = self.history.report_id().unwrap_or_default().to_owned();
        let next = prior.clone();
        div().flex().flex_wrap().gap_2()
            .when_some(self.history.warning.as_ref(), |panel, warning|
            {
                panel.child(label("connection-check-warning", warning.clone()).role(Role::Alert)
                    .aria_label(warning.clone()).text_color(rgb(0x942b1b)))
            })
            .when(count > 0, |panel|
            {
                panel.child(label("connection-check-position", format!("저장된 검사 {}번 · 총 {count}건", position + 1)))
            })
            .when(position > 0, |panel| panel.child(self.previous.track(control("connection-check-previous", "이전 검사", 78)
                .on_click(cx.listener(move |view, _, window, cx| view.select_connection_check(&prior, position - 1, window, cx))))))
            .when(position + 1 < count, |panel| panel.child(self.next.track(control("connection-check-next", "다음 검사", 79)
                .on_click(cx.listener(move |view, _, window, cx| view.select_connection_check(&next, position + 1, window, cx))))))
    }
}

/// @brief 선택한 현재 규칙과 같은 개정·기대·양단의 검사 근거만 표시한다.
pub(super) fn detail(record: &Value, report: &Value) -> Div
{
    let Some(row) = evidence::row_for(report, record) else
    {
        return div().child(label("connection-check-unrecorded", "선택한 규칙의 검사 행을 확인할 수 없습니다.".to_owned()));
    };
    let evidence = &report["connection_evidence"][text(&record["id"])];
    let verdict = evidence::status(row);
    let contact = evidence::contact(evidence);
    div().flex().flex_col().gap_1().child(label("connection-check-contact", format!("실제 DC 연결 · {contact} · {verdict}")))
        .child(label("connection-check-reason", text(&evidence["reason"]).to_owned()))
        .child(label("connection-check-message", crate::core_display::message(text(&row["message"])).to_owned()))
        .when(row["status"] != "passed", |panel| panel.children(rows(&row["field_paths"]).iter().enumerate().filter_map(|(index, value)|
        {
            Some(label(format!("connection-check-path-{index}"), value.as_str()?.to_owned()))
        })))
}

impl Workspace
{
    /// @brief 범위 전환은 명시적 검사를 실행하지 않는다.
    fn select_connection_scope(&mut self, scope: usize, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.connections.as_mut())
            && !view.editing() && scope < SCOPES.len()
        {
            view.verification.scope = scope;
            view.verification.refresh(&self.project);
            view.components.reset();
            view.error = None;
            cx.notify();
        }
    }

    /// @brief 이동하는 보고서의 원문을 검증하고 이번 선택에 맞는 첫 페이지를 연다.
    fn select_connection_check(&mut self, source: &str, position: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.connections.as_mut())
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
            check.archive.reset();
            view.components.reset();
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

    /// @brief 현재 저장본만 검사하고 기록에 실패하면 이전 검사를 새 판정으로 표시하지 않는다.
    fn check_saved_connections(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.connections.as_mut())
            && !view.editing() && self.project.head() == self.project.saved_revision()
            && !rows(&view.report["records"]).is_empty()
            && let Some(revision) = uuid(&view.report["revision_id"])
        {
            let scope = view.verification.scope;
            let result = self.project.desktop_check_saved_connections(revision, SCOPES[scope].0);
            view.verification.refresh(&self.project);
            view.components.reset();
            view.error = result.err().map(|error| error.to_string());
            if view.error.is_none() && view.verification.current(&view.report["revision_id"], true).is_some()
            {
                view.verification.focus.focus_after_layout(&self.scroll, window, cx);
            }
            cx.notify();
        }
    }
}

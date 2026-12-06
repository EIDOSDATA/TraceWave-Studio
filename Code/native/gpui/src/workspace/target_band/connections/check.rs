//! @brief 선택한 도체 범위에서 각 기대 관계의 저장 개정 판정을 표시한다.

use super::{Workspace, control, label, rows, section_title, text, uuid};
use crate::workspace::named_control;
use gpui::{Context, Div, FocusHandle, Role, Window, div, prelude::*, rgb};
use serde_json::Value;

const SCOPES: [(&str, &str); 3] = [("all", "전체 도체"), ("em", "EM 포함"), ("export", "출력 포함")];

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
        Self { scope: 0, reports: Default::default(), focus: cx.focus_handle().tab_index(77).tab_stop(true) }
    }

    pub(super) fn current<'a>(&'a self, saved: &Value, clean: bool) -> Option<&'a Value>
    {
        self.reports[self.scope].as_ref().filter(|report| clean && report["revision_id"] == *saved)
    }

    pub(super) fn row_for(&self, record: &Value, saved: &Value, clean: bool) -> Option<&Value>
    {
        let report = self.current(saved, clean)?;
        rows(&report["checks"]).iter().find(|check| check["details"]["connection_id"] == record["id"])
    }

    pub(super) fn render(&self, saved: &Value, clean: bool, cx: &mut Context<Workspace>) -> Div
    {
        let choices = SCOPES.into_iter().enumerate().map(|(index, (key, title))| {
            let selected = self.scope == index;
            named_control(format!("connection-check-scope-{key}"), title, 73 + index as isize)
                .role(Role::RadioButton).aria_selected(selected)
                .when(selected, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |view, _, _, cx| view.select_connection_scope(index, cx)))
        });
        let panel = div().flex().flex_col().gap_2().child(section_title("도체 검사 범위"))
            .child(div().id("connection-check-scope").accessibility_id("connection-check-scope")
                .role(Role::Group).aria_label("도체 검사 범위").flex().flex_wrap().gap_2().children(choices)
                .when(clean, |panel| panel.child(control("connection-check-run", "실제 연결 검사", 76)
                    .on_click(cx.listener(|view, _, window, cx| view.check_saved_connections(window, cx))))));

        let Some(report) = self.reports[self.scope].as_ref() else
        {
            return panel;
        };
        let current = self.current(saved, clean).is_some();
        let title = if current { "검사 개정" } else { "이전 검사 개정" };
        let counts = &report["counts"];
        let statistics = &report["statistics"];
        panel.child(div().id("connection-check-report").accessibility_id("connection-check-report")
            .role(Role::Group).aria_label("기대 연결 검사 결과").track_focus(&self.focus)
            .flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
            .focus(|style| style.border_color(rgb(0x125ca5)))
            .child(label("connection-check-revision", format!("{title} {} · {}", text(&report["revision_id"]), SCOPES[self.scope].1)))
            .child(label("connection-check-counts", format!("만족 {} · 위반 {} · 미평가 {}", counts["passed"], counts["failed"], counts["not_evaluated"])))
            .child(label("connection-check-shapes", format!("판정 가능 도체 {}개 · 치수 미정 {}개 · 범위에서 제외 {}개",
                statistics["resolved_shapes"], statistics["unresolved_shapes"], statistics["omitted_by_inclusion"])))
            .when(!current, |panel| panel.child(label("connection-check-stale",
                "현재 저장 개정을 검사하면 기대 관계별 새 판정이 표시됩니다.".to_owned()))))
    }
}

pub(super) fn status(row: Option<&Value>) -> &'static str
{
    match row.and_then(|row| row["status"].as_str())
    {
        Some("passed") => "만족",
        Some("failed") => "위반",
        _ => "미평가",
    }
}

pub(super) fn detail(record: &Value, row: &Value) -> Div
{
    let contact = match (row["status"].as_str(), record["kind"].as_str())
    {
        (Some("passed"), Some("connected")) | (Some("failed"), Some("isolated" | "parasitic")) => Some("같은 연결 성분"),
        (Some("failed"), Some("connected")) | (Some("passed"), Some("isolated" | "parasitic")) => Some("서로 다른 연결 성분"),
        _ => None,
    };
    let verdict = status(Some(row));
    let caption = contact.map_or_else(|| format!("실제 DC 연결 · {verdict}"),
        |contact| format!("실제 DC 연결 · {contact} · {verdict}"));

    div().flex().flex_col().gap_1().child(label("connection-check-contact", caption))
        .child(label("connection-check-message", text(&row["message"]).to_owned()))
        .when(row["status"] != "passed", |panel| panel.children(rows(&row["field_paths"]).iter().enumerate().filter_map(|(index, value)| {
            Some(label(format!("connection-check-path-{index}"), value.as_str()?.to_owned()))
        })))
}

impl Workspace
{
    fn select_connection_scope(&mut self, scope: usize, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.connections.as_mut())
        {
            view.verification.scope = scope;
            view.components.reset();
            view.error = None;
            cx.notify();
        }
    }

    fn check_saved_connections(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.connections.as_mut())
        {
            if let Some(revision) = uuid(&view.report["revision_id"])
            {
                let scope = view.verification.scope;
                match self.project.desktop_check_saved_connections(revision, SCOPES[scope].0)
                {
                    Ok(report) =>
                    {
                        view.verification.reports[scope] = Some(report);
                        view.components.reset();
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

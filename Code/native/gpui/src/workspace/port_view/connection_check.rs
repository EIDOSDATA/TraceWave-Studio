//! @brief 선택한 급전 양단의 DC 연결을 도체 포함 범위별로 조회한다.

use super::{Workspace, control, label, named_control, rows, section_title, text, uuid};
use gpui::{Context, Div, FocusHandle, Role, Window, div, prelude::*, rgb};
use serde_json::Value;
use std::collections::BTreeMap;
use uuid::Uuid;

const SCOPES: [(&str, &str); 2] = [("all", "전체 도체"), ("em", "EM 포함")];

pub(super) struct ConnectionCheck
{
    scope: usize,
    reports: BTreeMap<(Uuid, usize), Value>,
    focus: FocusHandle,
}

impl ConnectionCheck
{
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self { scope: 0, reports: BTreeMap::new(), focus: cx.focus_handle().tab_index(94).tab_stop(true) }
    }

    pub(super) fn render(&self, port: Option<Uuid>, saved: &Value, clean: bool, cx: &mut Context<Workspace>) -> Div
    {
        let report = port.and_then(|port| self.reports.get(&(port, self.scope)));
        let choices = SCOPES.into_iter().enumerate().map(|(index, (key, title))| {
            let selected = self.scope == index;
            named_control(format!("port-connection-scope-{key}"), title, 91 + index as isize)
                .role(Role::RadioButton).aria_selected(selected)
                .when(selected, |button| button.bg(rgb(0xdceaf8)))
                .on_click(cx.listener(move |view, _, _, cx| {
                    if let Some(ports) = &mut view.port_view
                    {
                        ports.connection.scope = index;
                        ports.error = None;
                        cx.notify();
                    }
                }))
        });
        let panel = div().flex().flex_col().gap_2().child(section_title("양단 전기 연결"))
            .child(div().flex().flex_wrap().gap_2().children(choices)
                .when(clean, |row| row.child(control("port-connection-run", "양단 DC 연결 검사", 93)
                    .on_click(cx.listener(|view, _, window, cx| view.run_port_connection(window, cx))))));
        let Some(report) = report else
        {
            return panel.child(label("port-terminal-check-state", "양단 DC · 미평가".to_owned()));
        };
        let current = clean && saved == &report["revision_id"];
        let assessment = match report["relation"].as_str()
        {
            Some("connected") => "연결",
            Some("separated") => "분리",
            _ => "미평가",
        };
        let (kind, title) = if current { ("검사 개정", "양단 DC") } else { ("이전 검사 개정", "이전 양단 DC") };
        panel.child(div().id("port-connection-report").accessibility_id("port-connection-report")
            .role(Role::Group).aria_label("급전 양단 전기 연결 검사 결과").track_focus(&self.focus)
            .flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
            .focus(|style| style.border_color(rgb(0x125ca5)))
            .child(label("port-terminal-check-state", format!("{title} · {assessment}")))
            .child(label("port-connection-revision", format!("{kind} {} · {}", text(&report["revision_id"]), SCOPES[self.scope].1)))
            .child(label("port-connection-reason", text(&report["reason"]).to_owned()))
            .children(["신호", "반환"].into_iter().enumerate().filter_map(|(index, title)| {
                let ids = rows(&report["actual_components"][index]);
                (!ids.is_empty()).then(|| label(format!("port-connection-component-{index}"), format!("{title} 연결 성분 · {}개 도체", ids.len())))
            })))
    }
}

impl Workspace
{
    /// @brief 현재 사용 중인 포트와 포함 범위만 검사하고 저장 자료는 읽기만 한다.
    fn run_port_connection(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(ports) = &mut self.port_view
        {
            if let (Some(id), Some(revision)) = (ports.selected, uuid(&ports.report["revision_id"]))
            {
                let scope = ports.connection.scope;
                match self.project.desktop_check_saved_port_connection(revision, id, SCOPES[scope].0)
                {
                    Ok(report) =>
                    {
                        ports.connection.reports.insert((id, scope), report);
                        ports.connection.focus.focus(window, cx);
                        ports.error = None;
                    }
                    Err(error) => ports.error = Some(error.to_string()),
                }
                cx.notify();
            }
        }
    }
}

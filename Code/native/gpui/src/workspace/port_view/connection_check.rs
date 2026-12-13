//! @brief 선택한 급전 양단의 DC 연결을 도체 포함 범위별로 조회한다.

use super::{Workspace, control, label, named_control, rows, section_title, text, uuid};
use super::FocusTarget;
use crate::result_view::table_with_spans;
use gpui::{Context, Div, Role, Window, div, prelude::*, rgb};
use serde_json::Value;
use std::collections::BTreeMap;
use uuid::Uuid;

const SCOPES: [(&str, &str); 2] = [("all", "전체 도체"), ("em", "EM 포함")];

/// @brief 전체 도체와 EM 모델의 실제 연결 결과는 같은 개정, 급전, 포함 범위와 양단에서만 재사용한다.
fn current_report(report: &Value, port: &Value, revision: &Value, scope: &str) -> bool
{
    uuid(revision).is_some() && &report["revision_id"] == revision
        && report["inclusion"] == scope && uuid(&port["id"]).is_some() && report["port_id"] == port["id"]
        && [0, 1].into_iter().all(|index: usize|
        {
            let terminal = &port["terminals"][index]["id"];
            uuid(terminal).is_some() && terminal == &report["terminal_ids"][index]
        })
}

/// @brief 도면 접촉과 기대 선언은 코어의 DC 연결 검사 결과에 영향을 주지 않는다.
fn assessment(report: &Value) -> &'static str
{
    match report["relation"].as_str()
    {
        Some("connected") => "연결",
        Some("separated") => "분리",
        _ => "미평가",
    }
}

pub(super) struct ConnectionCheck
{
    scope: usize,
    reports: BTreeMap<(Uuid, usize), Value>,
    focus: FocusTarget,
}

impl ConnectionCheck
{
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self { scope: 0, reports: BTreeMap::new(), focus: FocusTarget::port(94, window, cx) }
    }

    /// @brief 아직 검사하지 않은 범위, 과거 검사와 현재의 미평가를 서로 구별한다.
    fn overview(&self, port: &Value, saved: &Value, clean: bool) -> impl IntoElement
    {
        let items = SCOPES.into_iter().enumerate().map(|(index, (key, name))|
        {
            let report = uuid(&port["id"]).and_then(|id| self.reports.get(&(id, index)));
            let state = match report
            {
                Some(item) if clean && current_report(item, port, saved, key) => assessment(item),
                Some(_) => "재검사 필요",
                None => "검사 전",
            };
            (format!("port-connection-overview-{key}"), vec![name.to_owned(), state.to_owned()])
        }).collect();
        table_with_spans("port-connection-overview", "포함 범위별 양단 연결", &["도체 범위", "실제 DC 연결"], &[1, 1], items)
    }

    pub(super) fn render(&self, port: &Value, saved: &Value, clean: bool, cx: &mut Context<Workspace>) -> Div
    {
        let report = uuid(&port["id"]).and_then(|id| self.reports.get(&(id, self.scope)));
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
            .child(label("port-connection-policy", "도면의 접촉이나 기대 연결만으로 전기적 연결을 확정하지 않습니다.".to_owned()))
            .child(self.overview(port, saved, clean))
            .child(expectation_list(&port["connection_expectations"], "port-expectations", "기대 연결"))
            .child(div().flex().flex_wrap().gap_2().children(choices)
                .when(clean, |row| row.child(control("port-connection-run", "양단 DC 연결 검사", 93)
                    .on_click(cx.listener(|view, _, window, cx| view.run_port_connection(window, cx))))));
        let Some(report) = report else
        {
            return panel.child(label("port-terminal-check-state", "양단 DC · 미평가".to_owned()));
        };
        let current = clean && current_report(report, port, saved, SCOPES[self.scope].0);
        let assessment = assessment(report);
        let (kind, title) = if current { ("검사 개정", "양단 DC") } else { ("이전 검사 개정", "이전 양단 DC") };
        panel.child(self.focus.track_section(div().id("port-connection-report").accessibility_id("port-connection-report")
            .role(Role::Group).aria_label("급전 양단 전기 연결 검사 결과")
            .flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
            .focus(|style| style.border_color(rgb(0x125ca5)))
            .child(label("port-terminal-check-state", format!("{title} · {assessment}")))
            .when(!current, |panel| panel.child(label("port-connection-outdated",
                "현재 단자에 적용할 수 없는 이전 기록입니다. 저장 후 다시 검사하십시오.".to_owned())))
            .child(label("port-connection-revision", format!("{kind} {} · {}", text(&report["revision_id"]), SCOPES[self.scope].1)))
            .child(label("port-connection-reason", text(&report["reason"]).to_owned()))
            .children(["신호", "반환"].into_iter().enumerate().map(|(index, title)| {
                let ids = rows(&report["actual_components"][index]);
                div().flex().flex_col().gap_1()
                    .when(!current, |row| row.child(label(format!("port-connection-terminal-{index}"),
                        format!("이전 {title} 단자 · {}", text(&report["terminal_ids"][index])))))
                    .when(!ids.is_empty(), |row| row.child(label(format!("port-connection-component-{index}"),
                        format!("{title} 연결 성분 · {}개 도체", ids.len()))))
            }))
            .when(!current, |panel| panel.child(expectation_list(&report["expectations"], "port-previous-expectations", "이전 검사 개정의 기대 연결")))))
    }
}

#[cfg(test)]
mod tests
{
    use super::*;
    use serde_json::json;

    /// @brief 기대 선언이 있어도 미평가를 유지하고 순서·범위·개정·포트가 바뀌면 예전 결과만 남긴다.
    #[test]
    fn checked_pair_is_scoped_and_ordered_independently_from_expectations()
    {
        let [revision, id, a, b] = [1, 2, 3, 4].map(Uuid::from_u128);
        let mut port = json!({"id":id, "terminals":[{"id":a},{"id":b}]});
        let report = json!({"revision_id":revision, "port_id":id, "terminal_ids":[a,b], "inclusion":"em",
            "relation":"not_evaluated", "expectations":[{"relation":"연결"}]});
        assert_eq!(assessment(&report), "미평가");
        assert!(current_report(&report, &port, &json!(revision), "em"));
        assert!(!current_report(&report, &port, &json!(revision), "all"));
        assert!(!current_report(&report, &port, &json!(b), "em"));
        port["id"] = json!(b);
        assert!(!current_report(&report, &port, &json!(revision), "em"));
        port["id"] = json!(id);
        port["terminals"] = json!([{"id":b},{"id":a}]);
        assert!(!current_report(&report, &port, &json!(revision), "em"));
    }
}

/// @brief 같은 단자 쌍에 대한 여러 저장 선언을 검사 상태와 분리해 읽을 수 있게 한다.
fn expectation_list(value: &Value, id: &'static str, title: &'static str) -> impl IntoElement
{
    let entries = rows(value);
    div().id(id).accessibility_id(id).role(Role::Group).aria_label(title).flex().flex_col().gap_1()
        .child(section_title(title))
        .when(entries.is_empty(), |list| list.child(label(format!("{id}-empty"), "양단 기대 연결 미지정".to_owned())))
        .children(entries.iter().map(|rule| {
            let rule_id = text(&rule["id"]);
            label(format!("{id}-{rule_id}"), format!("{} · {} · {rule_id}", text(&rule["relation"]), text(&rule["name"])))
        }))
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

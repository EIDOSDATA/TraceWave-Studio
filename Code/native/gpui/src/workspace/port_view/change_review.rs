//! @brief 급전에 적용한 미저장 후보를 같은 급전의 저장본과 비교한다.

use super::{QUANTITIES, Workspace, control, field, label, rows, section_title, text, uuid};
use super::region_edit::COORDINATES;
use crate::result_view::table_with_spans;
use crate::workspace::input_review::Comparison;
use super::FocusTarget;
use gpui::{Context, Div, KeyDownEvent, Role, Window, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::Project;
use uuid::Uuid;

pub(in crate::workspace) struct PendingPort
{
    pub(super) revision: Uuid,
    pub(super) port: Uuid,
    pub(super) created: bool,
    saved: Value,
    name: String,
    differences: std::result::Result<Vec<(String, Comparison)>, String>,
}

impl PendingPort
{
    pub(super) fn new(project: &Project, report: &Value, revision: Uuid, id: Uuid) -> Self
    {
        let before = rows(&report["ports"]).iter().find(|port| uuid(&port["id"]) == Some(id));
        let candidate = project.desktop_applied_port(revision, id);
        let name = candidate.as_ref().ok().or(before).map_or("급전", |port| text(&port["name"])).to_owned();
        let differences = candidate.map(|after| diff(before, &after)).map_err(|error| error.to_string());
        Self { revision, port: id, created: before.is_none(), saved: report["revision_id"].clone(), name, differences }
    }

    pub(in crate::workspace) fn current(&self, project: &Project) -> bool
    {
        uuid(&self.saved) == Some(project.saved_revision()) && self.revision == project.head()
    }

    /// @brief 닫기 확인에는 적용 결과를 다시 읽은 비교표를 쓰고 후보 조회 실패도 함께 알린다.
    pub(in crate::workspace) fn review(&self) -> (String, Vec<Comparison>, Option<String>)
    {
        let title = format!("급전 변경 · {} · {}", self.name, self.port);
        match &self.differences
        {
            Ok(items) =>
            {
                let rows = items.iter().map(|(_, row)| row.clone()).collect();
                (title, rows, None)
            }
            Err(error) => (title, Vec::new(), Some(error.clone())),
        }
    }

    pub(super) fn render(&self, focus: &FocusTarget, cx: &mut Context<Workspace>) -> Div
    {
        let pane = div().w_full().min_w_0().flex().flex_col().gap_2().p_2().border_1().border_color(rgb(0xd0d8e3))
            .child(focus.track(div().id("port-review-heading").accessibility_id("port-review-heading").role(Role::Group)
                .aria_label("급전 변경 검토").child(section_title("급전 변경 검토"))))
            .child(label("port-review-identity", format!("{} · {}", self.name, self.port)))
            .child(label("port-review-saved", format!("저장 개정 {}", text(&self.saved))))
            .child(label("port-review-candidate", format!("미저장 후보 개정 {}", self.revision)))
            .child(div().flex().child(control("port-review-close", "검토 닫기", 71)
                .on_click(cx.listener(|view, _, window, cx| view.close_port_change_review(window, cx)))))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape"
                {
                    view.close_port_change_review(window, cx);
                    cx.stop_propagation();
                }
            }));
        match &self.differences
        {
            Ok(items) if items.is_empty() => pane.child(label("port-review-empty", "표시할 급전 값 변경이 없습니다.".to_owned())),
            Ok(items) => pane.child(table_with_spans("port-review-table", "저장 전 급전 변경", &["수량과 조건", "저장본", "미저장 후보"],
                &[1, 2, 2], items.iter().map(|(id, (field, saved, applied))|
                {
                    (id.clone(), vec![field.clone(), saved.clone(), applied.clone()])
                }).collect())),
            Err(error) => pane.child(div().id("port-review-error").accessibility_id("port-review-error").role(Role::Alert)
                .aria_label(error.clone()).child(error.clone())),
        }
    }
}

fn diff(before: Option<&Value>, after: &Value) -> Vec<(String, Comparison)>
{
    let old = before.map(values);
    let new = values(after);
    new.into_iter().enumerate().filter_map(|(index, (title, value))| {
        let previous = old.as_ref().map_or("급전 없음", |rows| rows[index].1.as_str());
        (previous != value).then(|| (format!("port-review-row-{index}"), (title.to_owned(), previous.to_owned(), value)))
    }).collect()
}

fn values(port: &Value) -> Vec<(&'static str, String)>
{
    let polarity = if field(port, "polarity") == "1" { "+1" } else { text(field(port, "polarity")) };
    let [x, y, z] = ["direction.0", "direction.1", "direction.2"].map(|key| text(field(port, key)));
    let mut values = vec![
        ("표시 이름", text(&port["name"]).to_owned()),
        ("신호 단자", terminal(&port["terminals"][0])),
        ("반환 단자", terminal(&port["terminals"][1])),
        ("급전 기준면", text(&port["reference_plane"]).to_owned()),
        ("여기 방향", format!("X {x} · Y {y} · Z {z}")),
        ("극성", polarity.to_owned()),
    ];
    values.extend(QUANTITIES.into_iter().chain(COORDINATES.map(|(key, _, title)| (key, title)))
        .map(|(key, title)| (title, quantity(port, key))));
    values
}

fn terminal(entry: &Value) -> String
{
    if let Some(id) = uuid(&entry["id"])
    {
        return format!("{} · {} · {id}", text(&entry["name"]), text(&entry["layer"]));
    }
    "미정".to_owned()
}

fn quantity(port: &Value, key: &str) -> String
{
    let value = field(port, &format!("{key}.value")).as_str().filter(|value| !value.is_empty());
    let displayed = value.map_or("미정".to_owned(), |value| format!("{value} {}", text(field(port, &format!("{key}.unit")))));
    if let Some(id) = uuid(field(port, &format!("{key}.parameter_id")))
    {
        return format!("{displayed} · 매개변수 {id}");
    }
    displayed
}

impl Workspace
{
    pub(super) fn open_port_change_review(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.port_view
        {
            if self.pending_port.as_ref().is_some_and(|pending| pending.current(&self.project))
            {
                view.review_open = true;
                view.review_heading.focus(window, cx);
                self.scroll.set_offset(Default::default());
                cx.notify();
            }
        }
    }

    fn close_port_change_review(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.port_view
        {
            view.review_open = false;
            view.review_focus.focus(window, cx);
            cx.notify();
        }
    }
}

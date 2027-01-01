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
        let heading = div().id("port-review-heading").accessibility_id("port-review-heading").role(Role::Group)
            .aria_label("급전 변경 검토").track_focus(&focus.handle())
            .child(section_title("급전 변경 검토").text_sm().font_weight(gpui::FontWeight::SEMIBOLD));
        let header = div().w_full().min_w_0().flex().flex_wrap().items_center().justify_between().gap_1()
            .child(heading)
            .child(control("port-review-close", "검토 닫기", 71)
                .on_click(cx.listener(|view, _, window, cx| view.close_port_change_review(window, cx))));
        // 좁은 패널에서도 먼저 대상과 바뀐 값을 읽고, 전체 식별자와 두 개정은 표 아래에서 대조한다.
        let pane = div().w_full().min_w_0().flex().flex_col().gap_2().p_2().border_1().border_color(rgb(0xd0d8e3))
            .child(focus.track_input_section(header))
            .child(label("port-review-name", self.name.clone()).truncate())
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape"
                {
                    view.close_port_change_review(window, cx);
                    cx.stop_propagation();
                }
            }));
        let pane = match &self.differences
        {
            Ok(items) if items.is_empty() => pane.child(label("port-review-empty", "표시할 급전 값 변경이 없습니다.".to_owned())),
            Ok(items) if has_terminal_change(items) => pane.child(terminal_comparison(items)),
            Ok(items) => pane.child(table_with_spans("port-review-table", "저장 전 급전 변경", &["수량과 조건", "저장본", "미저장 후보"],
                &[1, 1, 1], items.iter().map(|(id, (field, saved, applied))|
                {
                    (id.clone(), vec![field.clone(), saved.clone(), applied.clone()])
                }).collect())),
            Err(error) => pane.child(div().id("port-review-error").accessibility_id("port-review-error").role(Role::Alert)
                .aria_label(error.clone()).child(error.clone())),
        };
        pane.child(label("port-review-identity", format!("{} · {}", self.name, self.port)))
            .child(label("port-review-saved", format!("저장 개정 {}", text(&self.saved))))
            .child(label("port-review-candidate", format!("미저장 후보 개정 {}", self.revision)))
    }
}

/// @brief 두 단자 중 하나라도 바뀌면 긴 도체 이름과 전체 식별자를 패널 폭으로 읽는다.
fn has_terminal_change(items: &[(String, Comparison)]) -> bool
{
    items.iter().any(|(id, _)| matches!(id.as_str(), "port-review-row-1" | "port-review-row-2"))
}

/// @brief 각 변경의 수량·저장본·후보 순서와 셀 ID를 유지하고 세 칸을 세로로 배치한다.
fn terminal_comparison(items: &[(String, Comparison)]) -> gpui::Stateful<Div>
{
    let key = "port-review-table";
    div().id(key).accessibility_id(key).role(Role::Table).aria_label("저장 전 급전 변경")
        .aria_row_count(items.len()).aria_column_count(3).min_w_0().text_xs()
        .children(items.iter().enumerate().map(|(index, (id, (field, saved, applied)))|
        {
            let cells = [("", field), ("저장본", saved), ("미저장 후보", applied)];
            div().id(id.clone()).accessibility_id(id.clone()).role(Role::Row).aria_row_index(index)
                .min_w_0().border_1().border_color(rgb(0xd0d8e3))
                .children(cells.into_iter().enumerate().map(|(column, (title, value))|
                {
                    let key = format!("{id}-{column}");
                    let visible = if title.is_empty() { value.clone() } else { format!("{title} · {value}") };
                    div().id(key.clone()).accessibility_id(key).role(Role::Cell).aria_column_index(column)
                        .aria_label(value.clone()).min_w_0().px_1().py_1()
                        .when(column == 0, |cell| cell.bg(rgb(0xe8edf4)).font_weight(gpui::FontWeight::SEMIBOLD))
                        .when(column == 2, |cell| cell.bg(rgb(0xf4f6f9)))
                        .child(visible)
                }))
        }))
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

#[cfg(test)]
mod tests
{
    use super::{diff, has_terminal_change};
    use serde_json::json;

    /// @brief 같은 표시 이름으로 신호 또는 반환을 바꿔도 다른 한쪽은 제외하고 두 ID를 온전히 비교한다.
    #[test]
    fn terminal_rows_keep_full_identity_in_stacked_review()
    {
        let [signal, reference, replacement] = [1, 2, 3].map(uuid::Uuid::from_u128);
        let entry = |id: uuid::Uuid| json!({"id":id, "name":"파생 수식을 참조한 원호", "layer":"Test outer conductor"});
        let before = json!({"terminals":[entry(signal),entry(reference)]});
        assert!(!has_terminal_change(&diff(Some(&before), &before)));
        for (side, original) in [signal, reference].into_iter().enumerate()
        {
            let mut after = before.clone();
            after["terminals"][side] = entry(replacement);
            let rows = diff(Some(&before), &after);
            assert!(has_terminal_change(&rows));
            assert_eq!(rows.len(), 1);
            let (id, (_, saved, applied)) = &rows[0];
            assert_eq!(*id, format!("port-review-row-{}", side + 1));
            assert_eq!(*saved, format!("파생 수식을 참조한 원호 · Test outer conductor · {original}"));
            assert_eq!(*applied, format!("파생 수식을 참조한 원호 · Test outer conductor · {replacement}"));
        }
    }

    /// @brief P2의 상한만 바뀌면 첫 변경 행에 원래 수량 번호와 두 개정의 값 및 단위를 그대로 둔다.
    #[test]
    fn upper_limit_keeps_its_field_id_and_units_as_the_first_change()
    {
        let before = json!({"name":"P2","fields":[
            {"key":"validity_hz.min.value","value":"1.25"},
            {"key":"validity_hz.min.unit","value":"GHz"},
            {"key":"validity_hz.max.value","value":"3.75"},
            {"key":"validity_hz.max.unit","value":"GHz"}
        ]});
        let mut after = before.clone();
        after["fields"][2]["value"] = json!("3.5");
        let rows = diff(Some(&before), &after);
        assert!(!has_terminal_change(&rows));
        assert_eq!(rows, vec![("port-review-row-8".to_owned(),
            ("유효 대역 상한".to_owned(), "3.75 GHz".to_owned(), "3.5 GHz".to_owned()))]);
        after["fields"][0]["value"] = json!("1.5");
        let both = diff(Some(&before), &after);
        assert_eq!(both.len(), 2);
        assert_eq!(both[0].0, "port-review-row-7");
        assert_eq!(both[1], rows[0]);
    }
}

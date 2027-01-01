//! @brief 저장한 기대 연결과 분리, 대상 도체 및 출처를 조회한다.

use super::{Workspace, control, label, rows, section_title, text, uuid};
use crate::workspace::{FocusTarget, navigation_control};
use gpui::{Context, Div, FocusHandle, Role, Window, div, prelude::*, px, rgb};
use serde_json::Value;
use tracewave_core::{Error, HistoryStatus, Project, Result};
use super::rule_results::LinkedForm;
use uuid::Uuid;

mod check;
mod components;
mod draft;
mod edit;
mod evidence;
mod remove;
use check::Verification;
use components::Components;
use draft::Draft;
use remove::Removal;

const PAGE: usize = 8;

struct Applied
{
    revision: Uuid,
    record: Uuid,
    removed: bool,
}

pub(super) struct Connections
{
    report: Value,
    selected: Option<Uuid>,
    offset: usize,
    back: FocusHandle,
    from_results: bool,
    previous: FocusHandle,
    next: FocusHandle,
    rules: [FocusTarget; PAGE],
    new_focus: FocusTarget,
    edit_focus: FocusTarget,
    remove_focus: FocusHandle,
    undo_focus: FocusHandle,
    redo_focus: FocusHandle,
    draft: Option<Draft>,
    removal: Option<Removal>,
    pending: Option<Applied>,
    verification: Verification,
    components: Components,
    error: Option<String>,
}

impl Connections
{
    /// @brief 현재 규칙과 별도로 전체 도체의 검사 이력을 연다.
    fn new(project: &Project, report: Value, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let selected = rows(&report["records"]).first().and_then(|row| uuid(&row["id"]));
        Self { report, selected, offset: 0, back: cx.focus_handle().tab_index(65).tab_stop(true),
            previous: cx.focus_handle().tab_index(80).tab_stop(true), next: cx.focus_handle().tab_index(81).tab_stop(true),
            rules: std::array::from_fn(|i| FocusTarget::new(82 + i as isize, window, cx)),
            new_focus: FocusTarget::new(68, window, cx), edit_focus: FocusTarget::new(69, window, cx),
            remove_focus: cx.focus_handle().tab_index(70).tab_stop(true),
            undo_focus: cx.focus_handle().tab_index(71).tab_stop(true), redo_focus: cx.focus_handle().tab_index(72).tab_stop(true),
            draft: None, removal: None, pending: None, from_results: false, verification: Verification::new(project, window, cx),
            components: Components::new(window, cx), error: None }
    }

    pub(super) fn render(&self, from_constraints: bool, history: Option<&HistoryStatus>, cx: &mut Context<Workspace>) -> Div
    {
        if let Some(draft) = &self.draft
        {
            // @brief 같은 규칙을 다시 편집해도 취소한 초안의 접근성 단추는 재사용하지 않는다.
            return div().w_full().child(div().id(format!("connection-draft-{}", draft.command))
                .w_full().child(draft.render(self.error.as_deref(), cx)));
        }
        if let Some(removal) = &self.removal
        {
            return removal.render(self.error.as_deref(), cx);
        }
        let back = if self.from_results { "검사 결과로 돌아가기" }
            else if from_constraints { "기판 제약으로 돌아가기" } else { "목표로 돌아가기" };
        let records = rows(&self.report["records"]);
        let end = (self.offset + PAGE).min(records.len());
        let panel = div().w_full().flex().flex_col().gap_2().child(section_title("기대 연결과 분리"))
            .child(div().flex().flex_wrap().gap_2()
                .when(self.pending.is_none(), |row| row.child(control("connection-rules-back", back, 65).track_focus(&self.back)
                    .on_click(cx.listener(|view, _, window, cx| view.close_connections(window, cx)))))
                .when_some(history.filter(|_| self.pending.is_none()), |row, history| row
                    .child(self.new_focus.track(control("connection-rules-new", "새 기대 연결", 68)
                        .on_click(cx.listener(|view, _, window, cx| view.begin_connection_draft(true, window, cx)))))
                    .when(self.selected.is_some(), |row| row.child(self.edit_focus.track(control("connection-rules-edit", "선택한 연결 편집", 69)
                        .on_click(cx.listener(|view, _, window, cx| view.begin_connection_draft(false, window, cx)))))
                        .child(control("connection-rules-remove", "선택한 연결 삭제", 70).track_focus(&self.remove_focus)
                            .on_click(cx.listener(|view, _, window, cx| view.begin_connection_removal(window, cx)))))
                    .when(history.can_undo, |row| row.child(control("connection-rules-undo", "프로젝트 실행 취소", 71)
                        .track_focus(&self.undo_focus)
                        .on_click(cx.listener(|view, _, window, cx| view.run_connection_history(true, window, cx)))))
                    .when(history.can_redo, |row| row.child(control("connection-rules-redo", "프로젝트 다시 실행", 72)
                        .track_focus(&self.redo_focus)
                        .on_click(cx.listener(|view, _, window, cx| view.run_connection_history(false, window, cx)))))))
            .child(label("connection-rules-revision", format!("저장 개정 {}", text(&self.report["revision_id"]))))
            .when_some(self.pending.as_ref(), |panel, pending| panel.child(label("connection-rule-pending",
                format!("적용한 미저장 개정 {}", pending.revision))))
            .when_some(self.error.as_deref(), |panel, error| panel.child(div().id("connection-rules-error")
                .role(Role::Alert).aria_label(error.to_owned()).child(error.to_owned())));

        let saved = &self.report["revision_id"];
        let ready = history.is_some() && self.pending.is_none();
        let panel = panel.child(self.verification.render(saved, ready, !records.is_empty(), cx));
        if records.is_empty()
        {
            return panel.child(label("connection-rules-empty", "저장 개정에 기대 연결 규칙이 없습니다.".to_owned()));
        }

        let header = columns(&["연결 이름", "대상 A", "기대 관계", "대상 B", "연결 판정"])
            .id("connection-rules-header").accessibility_id("connection-rules-header")
            .role(Role::Group).aria_label("기대 연결 열 제목").px_2().bg(rgb(0xe3ebf4));
        let panel = panel.child(section_title("현재 저장 규칙"))
            .child(label("connection-rules-count", format!("기대 연결 {}~{end}번 · 총 {}개", self.offset + 1, records.len())))
            .child(div().flex().flex_wrap().gap_2()
                .when(self.offset > 0, |panel| panel.child(control("connection-rules-previous", "이전 연결 규칙", 80)
                    .track_focus(&self.previous)
                    .on_click(cx.listener(|view, _, window, cx| view.page_connections(true, window, cx)))))
                .when(end < records.len(), |panel| panel.child(control("connection-rules-next", "다음 연결 규칙", 81)
                    .track_focus(&self.next)
                    .on_click(cx.listener(|view, _, window, cx| view.page_connections(false, window, cx))))));
        let table = div().id("connection-rules-list").accessibility_id("connection-rules-list")
                .role(Role::Group).aria_label("저장 기대 연결과 분리").flex().flex_col().gap_1().child(header)
                .min_w_0().flex_basis(px(600.)).flex_grow(2.)
                .children(records[self.offset..end].iter().enumerate().filter_map(|(index, record)|
                {
                    let id = uuid(&record["id"])?;
                    let name = text(&record["name"]);
                    let relation = text(&record["relation"]);
                    let from = endpoint_label(&record["endpoints"][0]);
                    let to = endpoint_label(&record["endpoints"][1]);
                    let status = self.verification.status(record, saved, ready);
                    let active = self.selected == Some(id);
                    let mut caption = format!("{name} · 대상 A {from} · {relation} · 대상 B {to} · {status}");
                    if active
                    {
                        caption.push_str(" · 선택됨");
                    }
                    let select = navigation_control(format!("connection-rule-{id}"), name, 82 + index as isize, active)
                        .aria_label(caption)
                        .on_click(cx.listener(move |view, _, _, cx| view.select_connection(id, cx)));
                    Some(div().flex().gap_2().px_2().when(active, |row| row.bg(rgb(0xdceaf8)))
                        .child(self.rules[index].track(select).flex_1())
                        .child(div().id(format!("connection-rule-cells-{id}")).flex_basis(px(0.)).flex_grow(4.).min_w_0()
                            .child(columns(&[from, relation, to, status]))
                            .cursor_pointer().on_click(cx.listener(move |view, _, _, cx| view.select_connection(id, cx)))))
                }));
        let record = records.iter().find(|row| uuid(&row["id"]) == self.selected);
        panel.child(div().flex().flex_wrap().gap_3().items_start().child(table)
            .when_some(record, |panel, record|
            {
                let current = self.verification.current(saved, ready);
                panel.child(details(record, current).when_some(current, |detail, report|
                {
                    let Some(selection) = evidence::Selection::read(report, record) else
                    {
                        return detail;
                    };
                    detail.child(self.components.render(record, report, selection, cx))
                }))
            }))
    }

    fn page(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Workspace>)
    {
        let count = rows(&self.report["records"]).len();
        if backwards
        {
            self.offset = self.offset.saturating_sub(PAGE);
        }
        else if self.offset + PAGE < count
        {
            self.offset += PAGE;
        }

        self.selected = rows(&self.report["records"]).get(self.offset).and_then(|row| uuid(&row["id"]));
        self.components.reset();
        if self.offset == 0
        {
            self.next.focus(window, cx);
        }
        else if self.offset + PAGE >= count
        {
            self.previous.focus(window, cx);
        }
    }
}

/// @brief 끝 열의 위반만 강조하고 다른 열에 사용자가 적은 같은 문구는 그대로 둔다.
fn columns(values: &[&str]) -> Div
{
    div().flex().gap_2().children(values.iter().enumerate().map(|(index, value)|
    {
        div().flex_1().min_w_0().p_1().child((*value).to_owned())
            .when(index + 1 == values.len() && *value == "위반", |cell|
            {
                cell.text_color(rgb(0x942b1b)).bg(rgb(0xffeeee))
            })
    }))
}

fn endpoint_label(value: &Value) -> &str
{
    value["label"].as_str().or_else(|| value["id"].as_str()).unwrap_or("미정")
}

fn details(record: &Value, result: Option<&Value>) -> gpui::Stateful<Div>
{
    let sources = rows(&record["source_refs"]);
    div().id("connection-rule-detail").accessibility_id("connection-rule-detail").role(Role::Group)
        .aria_label("선택한 기대 연결").flex().flex_col().gap_2().min_w_0().flex_basis(px(290.)).flex_grow(1.)
        .p_2().border_1().border_color(rgb(0xd0d8e3))
        .child(section_title(format!("선택한 규칙 · {}", text(&record["name"]))))
        .child(label("connection-rule-id", format!("규칙 ID · {}", text(&record["id"]))))
        .child(label("connection-rule-relation", format!("기대 관계 · {}", text(&record["relation"]))))
        .children(["대상 A", "대상 B"].into_iter().enumerate().map(|(index, title)| {
            let value = &record["endpoints"][index];
            let name = endpoint_label(value);
            let caption = value["id"].as_str().filter(|id| *id != name)
                .map_or_else(|| format!("{title} · {name}"), |id| format!("{title} · {name} · {id}"));
            label(format!("connection-rule-endpoint-{index}"), caption)
        }))
        .when_some(result, |panel, result| panel.child(check::detail(record, result)))
        .when(!sources.is_empty(), |panel| panel.child(section_title("기대 관계 출처"))
            .children(sources.iter().enumerate().filter_map(|(index, source)| {
                Some(label(format!("connection-rule-source-{index}"), source.as_str()?.to_owned()))
            })))
}

impl Workspace
{
    pub(super) fn open_connections(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(band) = &mut self.target_band
        {
            let revision = self.project.saved_revision();
            match self.project.desktop_saved_connections(revision)
            {
                Ok(report) =>
                {
                    let connections = Connections::new(&self.project, report, window, cx);
                    connections.back.focus(window, cx);
                    band.connections = Some(connections);
                    band.edit_error = None;
                    self.scroll.set_offset(Default::default());
                }
                Err(error) =>
                {
                    if let Some(constraints) = &mut band.constraints
                    {
                        constraints.set_error(error.to_string());
                    }
                    else
                    {
                        band.edit_error = Some(error.to_string());
                    }
                }
            }
            cx.notify();
        }
    }

    /// @brief 검사에 기록된 기대 연결만 선택해 현재 저장 개정의 원래 편집을 연다.
    pub(super) fn open_connection_from_rule_results(&mut self, revision: Uuid, id: Uuid, window: &mut Window, cx: &mut Context<Self>) -> Result<()>
    {
        let report = self.project.desktop_saved_connections(revision)?;
        let mut connections = Connections::new(&self.project, report, window, cx);
        let index = rows(&connections.report["records"]).iter().position(|row| uuid(&row["id"]) == Some(id))
            .ok_or(Error::Conflict("검사에 기록된 기대 연결이 저장 개정에 없습니다."))?;
        connections.selected = Some(id);
        connections.offset = (index / PAGE) * PAGE;
        connections.from_results = true;
        let band = self.target_band.as_mut().ok_or(Error::Conflict("설계 규칙 화면을 먼저 여십시오."))?;
        band.connections = Some(connections);
        self.begin_connection_draft(false, window, cx);
        Ok(())
    }

    fn close_connections(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.return_to_rule_results(LinkedForm::Connection, window, cx)
        {
            if let Some(band) = &mut self.target_band
            {
                band.connections = None;
            }
            return;
        }
        if let Some(band) = &mut self.target_band
        {
            band.connections = None;
            let root = if band.draft.is_some() { &band.constraints_focus } else { &band.connections_focus };
            let focus = band.constraints.as_ref().map_or(root, |constraints| constraints.connections_focus());
            focus.focus(window, cx);
            self.scroll.set_offset(Default::default());
            cx.notify();
        }
    }

    fn select_connection(&mut self, id: Uuid, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.connections.as_mut())
        {
            view.selected = Some(id);
            view.components.reset();
            view.error = None;
            cx.notify();
        }
    }

    fn page_connections(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = self.target_band.as_mut().and_then(|band| band.connections.as_mut())
        {
            view.page(backwards, window, cx);
            cx.notify();
        }
    }
}

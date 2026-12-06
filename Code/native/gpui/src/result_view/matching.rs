//! @brief 외부 이상 RLC 정의의 원래 값과 독립적인 검토·저장 흐름을 표시한다.

mod definition;
mod coupling;

use gpui::{App, Context, Div, FocusHandle, Role, div, prelude::*, px, rgb};
use serde_json::Value;
use tracewave_core::Project;

use super::{action, array, source_button, status, table_with_spans};
use crate::workspace::{Workspace, control, section_title};
use definition::Draft;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Page
{
    #[default]
    Setup,
    Load,
    Result,
}

pub(super) struct MatchingView
{
    library: Value,
    selected: Value,
    draft: Option<Draft>,
    coupling: coupling::View,
    page: Page,
    notice: Option<(String, bool)>,
    new_focus: FocusHandle,
    load_focus: FocusHandle,
    load_page_focus: FocusHandle,
    result_focus: FocusHandle,
}

impl MatchingView
{
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self
    {
        Self {library:Value::Null, selected:Value::Null, draft:None, coupling:coupling::View::default(),page:Page::Setup,notice:None,
            new_focus:cx.focus_handle().tab_index(40).tab_stop(true),
            load_focus:cx.focus_handle().tab_index(43).tab_stop(true),
            load_page_focus:cx.focus_handle().tab_index(85).tab_stop(true),
            result_focus:cx.focus_handle().tab_index(44).tab_stop(true)}
    }

    pub(super) fn has_draft(&self) -> bool
    {
        self.draft.is_some() || self.coupling.has_draft()
    }

    pub(super) fn entry_focus(&self, cx: &App) -> FocusHandle
    {
        self.draft.as_ref().map(|draft| draft.entry_focus(cx)).or_else(|| self.coupling.entry_focus(cx))
            .unwrap_or_else(|| match self.page
            {
                Page::Setup => self.new_focus.clone(),
                Page::Load => self.load_focus.clone(),
                Page::Result => self.result_focus.clone(),
            })
    }

    pub(super) fn open(&mut self, project: &Project)
    {
        match project.network_library(project.head())
        {
            Ok(library) =>
            {
                self.library = library;
                if self.selected().is_none()
                {
                    self.selected = Value::Null;
                }
            }
            Err(error) =>
            {
                self.library = Value::Null;
                self.notice = Some((error.to_string(), true));
            }
        }
    }

    fn selected(&self) -> Option<&Value>
    {
        array(&self.library["circuits"]).iter().find(|record| record["id"] == self.selected)
    }

    pub(super) fn render_list(&self, cx: &mut Context<Workspace>) -> Div
    {
        let circuits = array(&self.library["circuits"]);
        div().w(px(275.)).flex_none().flex().flex_col().gap_2().child(section_title("저장된 회로"))
            .when(circuits.is_empty(), |panel| {
                panel.child(status("matching-empty", "저장된 외부 회로 정의가 없습니다.".to_owned()))
            })
            .children(circuits.iter().enumerate().map(|(index, record)| {
                let selected = record["id"] == self.selected;
                let id = record["id"].clone();
                let entry = format!("matching-circuit-{index}");
                let name = show(&record["name"]).to_owned();
                if self.has_draft()
                {
                    return status(entry, name);
                }
                source_button(entry, name, index, selected).on_click(action(cx, move |view, _| {
                    view.matching.selected = id.clone();
                    view.matching.coupling.clear_result();
                    view.matching.notice = None;
                }))
            }))
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let mut panel = div().flex().flex_col().gap_2();
        if let Some((message, failed)) = &self.notice
        {
            panel = panel.child(div().id("matching-notice").accessibility_id("matching-notice")
                .role(if *failed {Role::Alert} else {Role::Status}).aria_label(message.clone()).child(message.clone()));
        }
        if let Some(draft) = &self.draft
        {
            return panel.child(draft.render(cx));
        }
        let tabs = [("matching-page-setup","회로 구성",Page::Setup),("matching-page-load","입력 데이터",Page::Load),
            ("matching-page-result","결합 결과",Page::Result)];
        panel = panel.child(div().flex().flex_wrap().gap_2().children(tabs.into_iter().enumerate().map(|(index,(id,label,page))| {
            control(id,label,42 + index as isize).aria_selected(self.page == page)
                .when(self.page == page, |button| button.bg(rgb(0xe5eefc)))
                .when(page == Page::Load, |button| button.track_focus(&self.load_focus))
                .when(page == Page::Result, |button| button.track_focus(&self.result_focus))
                .on_click(action(cx, move |view, _| view.matching.page = page))
        })));
        match self.page
        {
            Page::Load => return panel.child(self.coupling.render_load(&self.library, self.selected(), &self.load_page_focus, cx)),
            Page::Result => return panel.child(self.coupling.render_result(&self.library, &self.selected, cx)),
            Page::Setup => (),
        }
        let selected = self.selected();
        panel.child(div().flex().flex_wrap().gap_2()
            .when(!self.has_draft(), |toolbar| toolbar.child(control("matching-new", "새 회로", 40).track_focus(&self.new_focus)
                .on_click(cx.listener(|workspace, _, window, cx| definition::begin(workspace, false, window, cx)))))
            .when(selected.is_some() && !self.has_draft(), |toolbar| toolbar.child(
                control("matching-copy", "선택 회로에서 새 정의", 41)
                    .on_click(cx.listener(|workspace, _, window, cx| definition::begin(workspace, true, window, cx))),
            )))
            .when_some(selected, |panel, record| {
                panel.child(status("matching-record-name", show(&record["name"]).to_owned()))
                    .child(status("matching-record-origin", format!("작성 기준 개정 {}", show(&record["created_revision"]))))
                    .child(summary(&record["display"]))
            })
    }
}

fn summary(display: &Value) -> Div
{
    let elements = array(&display["elements"]);
    let mut diagram = div().flex().flex_wrap().items_start().gap_2()
        .id("matching-ladder").accessibility_id("matching-ladder").role(Role::Group).aria_label("입력에서 부하 방향의 회로 연결")
        .child(status("matching-ladder-in", "입력".to_owned()));
    let mut table = Vec::with_capacity(elements.len());
    for (index, element) in elements.iter().enumerate()
    {
        let name = show(&element["name"]);
        let connection = connection_name(show(&element["connection"]));
        let kind = show(&element["kind"]);
        let value = element["value_text"].as_str().filter(|entry| !entry.is_empty())
            .map_or_else(|| "미정".to_owned(), |entry| format!("{entry} {}", show(&element["value_unit"])));
        let state = state_name(show(&element["state"]));
        diagram = diagram.child(div().flex().flex_col().items_center()
            .child(div().px_2().py_1().border_1().rounded(px(3.)).border_color(rgb(0x8298aa))
                .when(element["connection"] == "shunt", |cell| cell.bg(rgb(0xf1f5fb)))
                .child(status(format!("matching-ladder-{index}"), format!("{name} · {connection} {kind}")))));
        table.push((format!("matching-summary-{index}"),vec![name.to_owned(),connection.to_owned(),
            kind.to_owned(),value,state.to_owned(),quantity_state(&element["value"]["status"]).to_owned()]));
    }
    diagram = diagram.child(status("matching-ladder-load", "부하".to_owned()));
    let input = show(&display["input_reference_plane"]);
    let load = show(&display["load_reference_plane"]);
    div().flex().flex_col().gap_2().child(diagram)
        .child(status("matching-planes", format!("입력 기준면 {input} · 부하 기준면 {load}")))
        .child(table_with_spans("matching-elements", "외부 회로 소자의 원래 값",
            &["이름", "연결", "종류", "값", "상태", "수량 원본"], &[2,2,1,3,2,2],table))
        .children(array(&display["source_refs"]).iter().filter_map(Value::as_str).enumerate().map(|(index, reference)| {
            status(format!("matching-source-{index}"), format!("회로 출처 {reference}"))
        }))
}

fn show(value: &Value) -> &str
{
    value.as_str().filter(|text| !text.is_empty()).unwrap_or("미정")
}

fn connection_name(connection: &str) -> &str
{
    match connection
    {
        "series" => "직렬",
        "shunt" => "병렬",
        other => other,
    }
}

fn state_name(state: &str) -> &str
{
    match state
    {
        "connected" => "연결",
        "open" => "개방",
        "short" => "단락",
        "dnp" => "미실장",
        other => other,
    }
}

fn quantity_state(state: &Value) -> &str
{
    match state.as_str()
    {
        Some("user_entered") => "직접 입력",
        Some("source_default") => "출처 기준값",
        Some("estimated") => "추정값",
        _ => "미정",
    }
}

//! @brief 선택 급전의 해석 전 차단 진단과 해당 편집 입력을 연결한다.

use super::{FocusTarget, QUANTITIES, Workspace, control, field, label, named_control, rows, section_title, text, uuid};
use gpui::{Context, Div, Role, Window, div, prelude::*, rgb};
use serde_json::Value;
use std::collections::BTreeMap;
use uuid::Uuid;

mod terminal;

const PAGE: usize = 8;

#[derive(Clone, Copy)]
enum Input
{
    Quantity(&'static str),
    Region(Option<usize>),
    Binding(&'static str),
    Excitation(super::excitation_edit::ExcitationInput),
    Terminals(usize),
}

pub(super) struct Preflight
{
    reports: BTreeMap<Uuid, Value>,
    offset: usize,
    selected: Option<usize>,
    focus: FocusTarget,
    pub(super) input_focus: FocusTarget,
    pub(super) locate_focus: FocusTarget,
    previous: FocusTarget,
    next: FocusTarget,
}

impl Preflight
{
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        Self { reports: BTreeMap::new(), offset: 0, selected: None,
            focus: FocusTarget::port(96, window, cx), input_focus: FocusTarget::port(107, window, cx),
            locate_focus: FocusTarget::port(108, window, cx),
            previous: FocusTarget::port(97, window, cx),
            next: FocusTarget::port(98, window, cx) }
    }

    pub(super) fn reset_rows(&mut self)
    {
        self.offset = 0;
        self.selected = None;
    }

    pub(super) fn render(&self, port: &Value, saved: &Value, clean: bool, cx: &mut Context<Workspace>) -> Div
    {
        let panel = div().flex().flex_col().gap_2().child(section_title("해석 전 입력"))
            .when(clean, |panel| panel.child(div().flex().child(control("port-preflight-run", "급전 입력 검사", 95)
                .on_click(cx.listener(|view, _, window, cx| view.run_port_preflight(window, cx))))));
        let Some(id) = uuid(&port["id"]) else
        {
            return panel;
        };
        let Some(report) = self.reports.get(&id) else
        {
            return panel.child(label("port-preflight-state", "선택 급전의 입력을 검사하지 않았습니다.".to_owned()));
        };
        let current = clean && &report["revision_id"] == saved && uuid(&report["port_id"]) == Some(id);
        let revision = uuid(&report["revision_id"]);
        let caption = if current { "검사 개정" } else { "이전 검사 개정" };
        let diagnostics = rows(&report["diagnostics"]);
        let total = report["diagnostic_count"].as_u64().unwrap_or_default();
        let result = div().id("port-preflight-report").accessibility_id("port-preflight-report")
            .role(Role::Group).aria_label("선택 급전의 해석 전 입력 검사")
            .flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
            .focus(|style| style.border_color(rgb(0x125ca5)))
            .child(label("port-preflight-revision", format!("{caption} {} · EM 입력", text(&report["revision_id"]))))
            .child(label("port-preflight-state", format!("EM 입력 차단 · 선택 급전 {}개 · 프로젝트 {}개",
                report["port_input_diagnostic_count"], report["project_diagnostic_count"])))
            .child(label("port-preflight-pcb-state", format!("PCB 여기 지원 범위 차단 · 선택 급전 {}개 · 프로젝트 {}개",
                report["solver_port_diagnostic_count"], report["solver_project_diagnostic_count"])))
            .when((diagnostics.len() as u64) < total, |report| report.child(label("port-preflight-truncated",
                format!("관련 진단 {}개를 표시합니다.", diagnostics.len()))));
        if diagnostics.is_empty()
        {
            return panel.child(self.focus.track_section(result));
        }
        let end = (self.offset + PAGE).min(diagnostics.len());
        let selected = self.selected.unwrap_or(self.offset);
        let range = self.offset..end;
        let list = result.child(div().flex().flex_wrap().gap_2()
            .child(label("port-preflight-page", format!("{}~{end}번 · 총 {}개", self.offset + 1, diagnostics.len())))
                .when(self.offset > 0, |row| row.child(self.previous.track(control("port-preflight-previous", "이전 진단", 97)
                    .on_click(cx.listener(|view, _, window, cx| view.page_port_preflight(false, window, cx))))))
                .when(end < diagnostics.len(), |row| row.child(self.next.track(control("port-preflight-next", "다음 진단", 98)
                    .on_click(cx.listener(|view, _, window, cx| view.page_port_preflight(true, window, cx)))))))
            .children(range.clone().map(|index| {
                let row = &diagnostics[index];
                let title = format!("{} · {}", text(&row["code"]), text(&row["message_ko"]));
                named_control(format!("port-preflight-row-{index}"), title, 99 + (index - self.offset) as isize)
                    .aria_selected(selected == index).when(selected == index, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(ports) = &mut view.port_view
                        {
                            ports.preflight.selected = Some(index);
                            ports.location = None;
                            cx.notify();
                        }
                    }))
            }));
        let selected = if range.contains(&selected) { selected } else { self.offset };
        let row = &diagnostics[selected];
        panel.child(self.focus.track_section(list
            .children(rows(&row["field_paths"]).iter().enumerate().filter_map(|(index, path)| {
                Some(label(format!("port-preflight-path-{index}"), path.as_str()?.to_owned()))
            }))
            .when_some(revision.filter(|_| current).zip(input_for(port, row, id)), |result, (revision, input)| {
                result.child(div().flex().child(self.input_focus.track(control("port-preflight-input", "관련 입력 열기", 107)
                    .on_click(cx.listener(move |view, _, window, cx| view.open_port_preflight_input(revision, id, input, window, cx))))))
            })
            .when_some(revision.filter(|_| current).zip(terminal::excluded(port, row)), |result, (revision, (side, terminal))|
            {
                let title = ["신호 단자", "반환 단자"][side];
                let action = named_control("port-preflight-locate", format!("{title} 위치"), 108)
                    .aria_label(format!("EM 제외 · {title} 위치 · {terminal}"))
                    .on_click(cx.listener(move |view, _, window, cx|
                    {
                        view.locate_port_terminal(revision, terminal, side, Some(selected), window, cx);
                    }));
                result.child(div().flex().child(self.locate_focus.track(action)))
            })))
    }
}

/// @brief 같은 포트의 실제 경로가 가리키는 편집 버튼만 제공한다.
fn input_for(port: &Value, row: &Value, id: Uuid) -> Option<Input>
{
    let prefix = format!("ports.{id}");
    if row["code"] == "E_UNSUPPORTED" && row["details"]["scope"] == "pcb_excitation"
    {
        return rows(&row["field_paths"]).iter().filter_map(Value::as_str).find_map(|path| {
            let key = path.strip_prefix(&prefix)?.strip_prefix('.')?;
            match key
            {
                "direction" => Some(Input::Excitation(super::excitation_edit::ExcitationInput::Direction)),
                "polarity" => Some(Input::Excitation(super::excitation_edit::ExcitationInput::Polarity)),
                _ => None,
            }
        });
    }
    if row["code"] != "E_PORT"
    {
        return None;
    }
    if let Some(side) = terminal::side(row, id)
    {
        return Some(Input::Terminals(side));
    }
    rows(&row["field_paths"]).iter().filter_map(Value::as_str).find_map(|path| {
        if path == prefix
        {
            return Some(Input::Terminals(0));
        }
        let key = path.strip_prefix(&prefix)?.strip_prefix('.')?;
        if key == "excitation_box"
        {
            return Some(Input::Region(None));
        }
        let (key, direct) = if let Some((coordinate, key)) = super::region_edit::diagnostic_coordinate(key)
        {
            (key, Input::Region(Some(coordinate)))
        }
        else
        {
            let (key, _) = QUANTITIES.into_iter().find(|(name, _)| *name == key)?;
            (key, Input::Quantity(key))
        };
        Some(if field(port, &format!("{key}.mode")) == "parameter" { Input::Binding(key) } else { direct })
    })
}

impl Workspace
{
    fn run_port_preflight(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(ports) = &mut self.port_view
        {
            if let (Some(id), Some(revision)) = (ports.selected, uuid(&ports.report["revision_id"]))
            {
                match self.project.desktop_check_saved_port_input(revision, id)
                {
                    Ok(report) =>
                    {
                        ports.preflight.reports.insert(id, report);
                        ports.location = None;
                        ports.preflight.reset_rows();
                        ports.preflight.focus.focus(window, cx);
                        ports.error = None;
                    }
                    Err(error) => ports.error = Some(error.to_string()),
                }
                cx.notify();
            }
        }
    }

    fn page_port_preflight(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(ports) = &mut self.port_view
        {
            if let Some(report) = ports.selected.and_then(|port| ports.preflight.reports.get(&port))
            {
                let count = rows(&report["diagnostics"]).len();
                let results = &mut ports.preflight;
                if forward && results.offset + PAGE < count
                {
                    results.offset += PAGE;
                }
                if !forward
                {
                    results.offset = results.offset.saturating_sub(PAGE);
                }
                results.selected = None;
                ports.location = None;
                if results.offset == 0
                {
                    results.next.focus(window, cx);
                }
                else if results.offset + PAGE >= count
                {
                    results.previous.focus(window, cx);
                }
                cx.notify();
            }
        }
    }

    fn open_port_preflight_input(&mut self, revision: Uuid, port: Uuid, input: Input, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.has_input_review() || self.port_view.as_ref().is_some_and(|ports| ports.editing())
        {
            return;
        }
        if self.project.head() != revision || self.project.saved_revision() != revision
            || self.port_view.as_ref().and_then(|view| view.selected) != Some(port)
        {
            if let Some(ports) = &mut self.port_view
            {
                ports.error = Some("현재 저장 개정의 선택 급전을 다시 검사하십시오.".to_owned());
                cx.notify();
            }
            return;
        }
        match input
        {
            Input::Quantity(key) => self.begin_port_draft_at(Some(key), window, cx),
            Input::Region(coordinate) => self.begin_port_region_draft(coordinate, window, cx),
            Input::Binding(key) => self.begin_port_binding(Some(key), window, cx),
            Input::Excitation(field) => self.begin_port_excitation_draft(field, window, cx),
            Input::Terminals(side) => self.begin_port_terminal_draft_at(side, window, cx),
        }
        if let Some(ports) = &mut self.port_view
        {
            ports.from_preflight = ports.editing();
        }
    }
}

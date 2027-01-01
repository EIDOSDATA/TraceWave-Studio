//! @brief 현재 저장 개정의 급전 조건과 같은 개정에 연결된 단자를 표시한다.

use super::focus_reveal::FocusTarget;
use super::{Workspace, control, label, named_control, section_title};
use gpui::{Context, Div, FocusHandle, Role, Window, div, prelude::*, rgb};
use serde_json::Value;
use tracewave_core::Project;
use uuid::Uuid;

mod binding_edit;
mod change_review;
mod connection_check;
mod departure;
mod edit;
mod excitation_edit;
mod location;
pub(super) mod panel;
mod preflight;
mod region_edit;
mod sources;
mod terminal_edit;
#[cfg(test)]
mod tests;
use preflight::Preflight;
use binding_edit::BindingDraft;
pub(super) use change_review::PendingPort;
use connection_check::ConnectionCheck;
use edit::Draft;
use excitation_edit::{ExcitationDraft, ExcitationInput};
use region_edit::RegionDraft;
use sources::SourcesView;
use terminal_edit::TerminalDraft;
use crate::result_view::ResultView;

const QUANTITIES: [(&str, &str); 3] = [
    ("resistance", "포트 저항"), ("validity_hz.min", "유효 대역 하한"), ("validity_hz.max", "유효 대역 상한"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section
{
    Definition,
    Terminals,
    Sources,
}

impl Section
{
    const ITEMS: [(Self, &'static str, &'static str); 3] = [
        (Self::Definition, "definition", "포트 정의"),
        (Self::Terminals, "terminals", "단자 연결"),
        (Self::Sources, "sources", "출처와 기준면"),
    ];
}

pub(super) struct PortView
{
    report: Value,
    selected: Option<Uuid>,
    section: Section,
    inspection: gpui::ScrollHandle,
    focus: FocusHandle,
    edit_focus: FocusTarget,
    terminal_focus: FocusTarget,
    create_focus: FocusTarget,
    region_focus: FocusTarget,
    excitation_focus: FocusTarget,
    binding_focus: FocusTarget,
    review_focus: FocusTarget,
    review_heading: FocusTarget,
    locate_focus: [FocusTarget; 2],
    location: Option<location::Location>,
    draft: Option<Draft>,
    terminal_draft: Option<TerminalDraft>,
    region_draft: Option<RegionDraft>,
    excitation_draft: Option<ExcitationDraft>,
    binding_draft: Option<BindingDraft>,
    connection: ConnectionCheck,
    preflight: Preflight,
    sources: SourcesView,
    from_preflight: bool,
    review_open: bool,
    error: Option<String>,
}

impl PortView
{
    fn new(report: Value, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let mut view = Self { report: Value::Null, selected: None, section: Section::Definition,
            inspection: gpui::ScrollHandle::new(),
            focus: cx.focus_handle().tab_index(69).tab_stop(true), edit_focus: FocusTarget::port(89, window, cx),
            terminal_focus: FocusTarget::port(90, window, cx), create_focus: FocusTarget::port(71, window, cx),
            region_focus: FocusTarget::port(90, window, cx),
            excitation_focus: FocusTarget::port(91, window, cx), binding_focus: FocusTarget::port(92, window, cx),
            review_focus: FocusTarget::port(84, window, cx), review_heading: FocusTarget::port(70, window, cx),
            locate_focus: [88, 89].map(|order| FocusTarget::port(order, window, cx)),
            location: None,
            draft: None, terminal_draft: None, region_draft: None, excitation_draft: None, binding_draft: None,
            connection: ConnectionCheck::new(window, cx),
            preflight: Preflight::new(window, cx), sources: SourcesView::new(window, cx), from_preflight: false,
            review_open: false, error: None };
        view.refresh(report, None);
        view
    }

    pub(super) fn refresh(&mut self, report: Value, pending: Option<&PendingPort>)
    {
        self.location = None;
        let ports = rows(&report["ports"]);
        if report["revision_id"] != self.report["revision_id"]
        {
            if let Some(pending) = pending
            {
                if pending.created && uuid(&report["revision_id"]) == Some(pending.revision)
                {
                    self.selected = Some(pending.port);
                }
                if self.section == Section::Terminals && self.selected == Some(pending.port)
                    && uuid(&report["revision_id"]) == Some(pending.revision)
                {
                    self.connection.after_save(pending.port, pending.revision);
                }
            }
            self.review_open = false;
            self.sources.reset();
        }
        self.selected = self.selected.filter(|id| ports.iter().any(|port| uuid(&port["id"]) == Some(*id)))
            .or_else(|| ports.first().and_then(|port| uuid(&port["id"])));
        self.report = report;
        self.error = None;
    }

    pub(super) fn editing(&self) -> bool
    {
        self.draft.is_some() || self.terminal_draft.is_some() || self.region_draft.is_some()
            || self.excitation_draft.is_some() || self.binding_draft.is_some()
    }

    pub(super) fn showing_sources(&self) -> bool
    {
        self.section == Section::Sources && !self.editing()
    }

    pub(super) fn render(&self, project: &Project, results: Option<&ResultView>, selected: Option<Uuid>,
        pending: Option<&PendingPort>, cx: &mut Context<Workspace>) -> Div
    {
        if let Some(draft) = &self.draft
        {
            return draft.render(self.error.as_deref(), cx);
        }
        if let Some(draft) = &self.terminal_draft
        {
            return draft.render(self.error.as_deref(), cx);
        }
        if let Some(draft) = &self.region_draft
        {
            return draft.render(self.error.as_deref(), cx);
        }
        if let Some(draft) = &self.excitation_draft
        {
            return draft.render(self.error.as_deref(), cx);
        }
        if let Some(draft) = &self.binding_draft
        {
            return draft.render(self.error.as_deref(), cx);
        }
        let pending = pending.filter(|pending| pending.current(project));
        if let Some(change) = pending.filter(|_| self.review_open)
        {
            return change.render(&self.review_heading, cx);
        }
        let revision = uuid(&self.report["revision_id"]);
        let current = revision.is_some_and(|revision| revision == project.saved_revision() && revision == project.head());
        let ports = rows(&self.report["ports"]);
        let pane = div().w_full().min_w_0().flex().flex_col().gap_2().child(section_title("급전 포트"))
            .child(div().id("ports-header").accessibility_id("ports-header").role(Role::Group).aria_label("저장된 급전 포트")
                .track_focus(&self.focus).flex().flex_wrap().gap_2()
                .child(control("ports-close", "닫기", 70)
                    .on_click(cx.listener(|view, _, window, cx| view.close_saved_ports(window, cx))))
                .when(current, |header| header.child(self.create_focus.track(control("ports-new", "새 집중 포트", 71)
                    .on_click(cx.listener(|view, _, window, cx| view.begin_new_port(window, cx)))))))
            .when_some(revision, |panel, revision| panel.child(label("ports-revision", format!("저장 개정 {revision}"))))
            .when(!current && pending.is_none(), |panel| panel.child(label("ports-unsaved", "저장 개정의 급전을 조회 중입니다.".to_owned())))
            .when_some(pending, |panel, pending| panel.child(label("ports-pending",
                format!("적용한 미저장 급전 개정 {}", pending.revision)))
                .child(div().flex().child(self.review_focus.track(control("port-review-open", "급전 변경 검토", 84)
                    .on_click(cx.listener(|view, _, window, cx| view.open_port_change_review(window, cx)))))))
            .when_some(self.error.as_deref(), |panel, error| panel.child(div().id("ports-error").accessibility_id("ports-error")
                .role(Role::Alert).aria_label(error.to_owned()).child(error.to_owned())));
        let Some(port) = ports.iter().find(|port| uuid(&port["id"]) == self.selected) else
        {
            return pane.child(label("ports-empty", "저장된 급전 포트가 없습니다.".to_owned()));
        };
        pane.child(div().id("ports-list").accessibility_id("ports-list").role(Role::Group).aria_label("저장 급전 선택")
            .flex().flex_wrap().gap_2().children(ports.iter().enumerate().filter_map(|(index, port)| {
                let id = uuid(&port["id"])?;
                let selected = self.selected == Some(id);
                Some(named_control(format!("port-option-{id}"), text(&port["name"]).to_owned(), 72 + index as isize)
                    .aria_selected(selected).when(selected, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(ports) = &mut view.port_view
                        {
                            if ports.selected != Some(id)
                            {
                                ports.sources.reset();
                            }
                            ports.selected = Some(id);
                            ports.location = None;
                            ports.preflight.reset_rows();
                            ports.error = None;
                            cx.notify();
                        }
                    })))
            })))
            .child(div().id("ports-sections").accessibility_id("ports-sections").role(Role::Group).aria_label("급전 조건 보기")
                .flex().flex_wrap().gap_2().children(Section::ITEMS.into_iter().enumerate().map(|(index, (section, key, title))| {
                    let selected = self.section == section;
                    named_control(format!("ports-section-{key}"), title, 85 + index as isize)
                        .when(selected, |button| button.bg(rgb(0xe7f1ff))
                            .aria_label(format!("{title} · 선택됨")).text_color(rgb(0x1464ce)))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if let Some(ports) = &mut view.port_view
                            {
                                if ports.section != section
                                {
                                    ports.sources.reset();
                                    view.scroll.set_offset(Default::default());
                                }
                                ports.section = section;
                                ports.location = None;
                                ports.error = None;
                                cx.notify();
                            }
                        }))
                })))
            .child(match self.section
            {
                Section::Definition => definition(port).when(current, |panel| {
                    panel.child(div().flex().flex_wrap().gap_2()
                        .child(self.edit_focus.track(control("ports-edit", "포트 조건 편집", 89)
                            .on_click(cx.listener(|view, _, window, cx| view.begin_port_draft(window, cx)))))
                        .child(self.region_focus.track(control("ports-edit-region", "급전 영역 편집", 90)
                            .on_click(cx.listener(|view, _, window, cx| view.begin_port_region_draft(None, window, cx)))))
                        .child(self.excitation_focus.track(control("ports-edit-excitation", "여기 방향과 극성 편집", 91)
                            .on_click(cx.listener(|view, _, window, cx| view.begin_port_excitation_draft(ExcitationInput::Direction, window, cx)))))
                        .child(self.binding_focus.track(control("ports-edit-binding", "급전 매개변수 연결", 92)
                            .on_click(cx.listener(|view, _, window, cx| view.begin_port_binding(None, window, cx))))))
                }).child(region_edit::summary(port)),
                Section::Terminals => terminals(port, revision.filter(|_| current), selected, &self.locate_focus, cx).when(current, |panel| {
                    panel.child(div().flex().child(self.terminal_focus.track(control("ports-edit-terminals", "단자 편집", 90)
                        .on_click(cx.listener(|view, _, window, cx| view.begin_port_terminal_draft(window, cx))))))
                }).child(self.connection.render(port, &self.report["revision_id"], current, cx))
                    .child(self.preflight.render(port, &self.report["revision_id"], current, cx)),
                Section::Sources => self.sources.render(port, &self.report["revision_id"], results, cx),
            })
    }
}

fn rows(value: &Value) -> &[Value]
{
    value.as_array().map_or(&[], Vec::as_slice)
}

fn uuid(value: &Value) -> Option<Uuid>
{
    Uuid::parse_str(value.as_str()?).ok()
}

fn text(value: &Value) -> &str
{
    value.as_str().filter(|text| !text.is_empty()).unwrap_or("미정")
}

fn field<'a>(port: &'a Value, key: &str) -> &'a Value
{
    rows(&port["fields"]).iter().find(|row| row["key"] == key).map_or(&Value::Null, |row| &row["value"])
}

fn definition(port: &Value) -> Div
{
    let kind = if port["kind"] == "lumped" { "집중 포트" } else { text(&port["kind"]) };
    div().flex().flex_col().gap_1().child(label("port-definition-kind", format!("포트 종류 · {kind}")))
        .child(label("port-definition-id", format!("고유 ID {}", text(&port["id"]))))
        .children(QUANTITIES.into_iter().map(|(key, title)| {
            let raw = field(port, &format!("{key}.value"));
            let number = if raw.as_str().is_some_and(|value| !value.is_empty())
            {
                format!("{} {}", text(raw), text(field(port, &format!("{key}.unit"))))
            }
            else
            {
                "미정".to_owned()
            };
            label(format!("port-definition-{key}"), format!("{title} · {number}"))
        }))
        .child(excitation_edit::summary(port))
}

/// @brief 현재 저장 개정에서 실제로 선택한 도체가 연결된 단자만 강조한다.
fn terminals(port: &Value, revision: Option<Uuid>, selected: Option<Uuid>, locate: &[FocusTarget; 2], cx: &mut Context<Workspace>) -> Div
{
    let marker = &port["marker"];
    let marker_text = match (marker["point_mm"][0].as_f64(), marker["point_mm"][1].as_f64())
    {
        (Some(x), Some(y)) => format!("2D 급전 중심 · X {x:.4} mm · Y {y:.4} mm"),
        _ => format!("2D 급전 중심 미정 · {}", text(&marker["reason"])),
    };
    div().flex().flex_col().gap_2().child(label("port-marker-position", marker_text))
        .child(excitation_edit::summary(port))
        .children(["신호 단자", "반환 단자"].into_iter().enumerate().map(|(index, title)| {
            let terminal = &port["terminals"][index];
            let name = text(&terminal["name"]);
            let layer = text(&terminal["layer"]);
            let em = match terminal["included_in_em"].as_bool()
            {
                Some(true) => "EM 포함",
                Some(false) => "EM 제외",
                _ => "EM 포함 미정",
            };
            let active = revision.is_some() && selected.is_some() && uuid(&terminal["id"]) == selected;
            div().flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
                .when(active, |card| card.bg(rgb(0xeaf3ff)).border_color(rgb(0x125ca5))
                    .child(label("port-selected-terminal", format!("도면에서 선택한 {title}"))))
                .child(label(format!("port-terminal-{index}"), format!("{title} · {name} · {layer} · {em}")))
                .when_some(uuid(&terminal["id"]), |card, id| card.child(label(format!("port-terminal-id-{index}"), id.to_string()))
                    .when_some(revision.filter(|_| terminal["name"].is_string()), |card, revision| {
                        card.child(locate[index].track(named_control(format!("port-locate-{id}"), format!("{title} 위치"), 88 + index as isize)
                            .aria_label(format!("{title} · {name} · 2D 설계에서 찾기 · {id}"))
                            .on_click(cx.listener(move |view, _, window, cx|
                            {
                                view.locate_port_terminal(revision, id, index, None, window, cx);
                            }))))
                    }))
        }))
}

impl Workspace
{
    /// @brief 열린 초안 하나만 버리고 진단이나 원래 편집 단추로 돌아간다.
    pub(super) fn discard_port_editor(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.port_view else
        {
            return;
        };
        let target = if view.draft.take().is_some()
        {
            &view.edit_focus
        }
        else if view.region_draft.take().is_some()
        {
            &view.region_focus
        }
        else if view.excitation_draft.take().is_some()
        {
            &view.excitation_focus
        }
        else if view.binding_draft.take().is_some()
        {
            &view.binding_focus
        }
        else if let Some(draft) = view.terminal_draft.take()
        {
            if draft.creating() { &view.create_focus } else { &view.terminal_focus }
        }
        else
        {
            return;
        };
        view.error = None;
        if std::mem::take(&mut view.from_preflight)
        {
            view.preflight.input_focus.focus(window, cx);
        }
        else
        {
            target.focus(window, cx);
        }
        cx.notify();
    }

    /// @brief 조회 중인 저장 개정을 명시하고 기본 급전 정의에 초점을 둔다.
    pub(super) fn open_saved_ports(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.port_view.as_ref().is_some_and(PortView::editing)
        {
            return;
        }
        self.cancel_board_drag(cx);
        match self.project.desktop_saved_ports(self.project.saved_revision())
        {
            Ok(report) =>
            {
                if let Some(ports) = &mut self.port_view
                {
                    ports.refresh(report, self.pending_port.as_ref());
                }
                else
                {
                    self.port_view = Some(PortView::new(report, window, cx));
                }
                if let Some(ports) = &self.port_view
                {
                    ports.inspection.set_offset(Default::default());
                    ports.focus.focus(window, cx);
                }
                self.name_list = None;
                self.compact_design.edit_properties();
                self.error = None;
                self.scroll.set_offset(Default::default());
            }
            Err(error) => self.error = Some(error.to_string()),
        }
        cx.notify();
    }

    fn close_saved_ports(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        self.port_view = None;
        if let Some(focus) = &self.port_view_focus
        {
            focus.focus(window, cx);
        }
        cx.notify();
    }

}

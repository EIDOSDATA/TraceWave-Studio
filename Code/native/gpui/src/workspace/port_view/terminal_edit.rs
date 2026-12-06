//! @brief 저장 포트의 양단을 안정 ID로 고르고 도면 선택을 같은 초안에 반영한다.

use super::{Workspace, control, field, label, named_control, rows, section_title, text, uuid};
use super::edit::Input;
use gpui::{Context, Div, FocusHandle, KeyDownEvent, Pixels, Point, Role, Window, div, prelude::*, rgb};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

const PAGE_SIZE: usize = 8;
const TERMINALS: [(&str, &str); 2] = [
    ("positive_geometry_id", "신호 단자"), ("reference_geometry_id", "반환 단자"),
];

pub(super) struct TerminalDraft
{
    port: Uuid,
    revision: Uuid,
    command: Uuid,
    name: String,
    new_name: Option<Input>,
    original: [Option<Uuid>; 2],
    terminals: [Option<Uuid>; 2],
    choices: Vec<(Uuid, String)>,
    active: Option<usize>,
    drawing_pick: bool,
    offset: usize,
    side_focus: [FocusHandle; 2],
    previous: FocusHandle,
    next: FocusHandle,
}

impl TerminalDraft
{
    fn new(port: &Value, revision: Uuid, create: bool, cx: &mut Context<Workspace>) -> Result<Self>
    {
        let id = uuid(&port["id"]).ok_or(Error::Integrity("편집할 포트의 ID가 없습니다."))?;
        let terminals = TERMINALS.map(|(key, _)| uuid(field(port, key)));
        let definition = rows(&port["fields"]).iter().find(|field| field["key"] == TERMINALS[0].0)
            .ok_or(Error::Integrity("포트 신호 단자의 선택지가 없습니다."))?;
        let choices = rows(&definition["choices"]).iter().filter_map(|choice| {
            Some((uuid(&choice["value"])?, choice["label"].as_str()?.to_owned()))
        }).collect();
        let name = text(&port["name"]).to_owned();
        let new_name = create.then(|| Input::new("new-port-name", "포트 표시 이름".to_owned(), name.clone(), 91, cx));
        Ok(Self { port: id, revision, command: Uuid::new_v4(), name, new_name,
            original: terminals, terminals, choices, active: None, drawing_pick: false, offset: 0,
            side_focus: [92, 93].map(|order| cx.focus_handle().tab_index(order).tab_stop(true)),
            previous: cx.focus_handle().tab_index(96).tab_stop(true), next: cx.focus_handle().tab_index(97).tab_stop(true) })
    }

    fn name(&self, id: Option<Uuid>) -> &str
    {
        self.choices.iter().find(|(candidate, _)| Some(*candidate) == id).map_or("미정", |(_, name)| name)
    }

    fn values(&self, cx: &Context<Workspace>) -> Result<Value>
    {
        let mut values = Map::new();
        if let Some(name) = &self.new_name
        {
            values.insert("name".to_owned(), json!(name.committed(cx)?));
            if self.terminals.iter().any(Option::is_none)
            {
                return Err(Error::Port("신호 단자와 반환 단자의 도체를 각각 선택하십시오."));
            }
        }
        for (index, (key, _)) in TERMINALS.into_iter().enumerate()
        {
            if self.terminals[index] != self.original[index]
            {
                let id = self.terminals[index].ok_or(Error::Port("포트 단자 도체를 선택하십시오."))?;
                values.insert(key.to_owned(), json!(id));
            }
        }
        if values.is_empty()
        {
            return Err(Error::Conflict("변경할 포트 단자를 선택하십시오."));
        }
        Ok(Value::Object(values))
    }

    pub(super) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        let create = self.new_name.is_some();
        let committed = self.new_name.as_ref().is_none_or(|name| name.committed(cx).is_ok());
        div().w_full().min_w_0().flex().flex_col().gap_2().p_2().border_1().border_color(rgb(0xd0d8e3))
            .child(section_title(if create { "새 집중 포트" } else { "급전 단자 편집" }))
            .child(label("port-terminal-draft-port", if create { format!("새 급전 ID {}", self.port) } else { format!("{} · {}", self.name, self.port) }))
            .when_some(self.new_name.as_ref(), |panel, name| panel.child(name.render())
                .child(label("port-terminal-new-details", "저항, 유효 대역과 급전 영역은 미정으로 시작합니다.".to_owned())))
            .children(TERMINALS.into_iter().enumerate().map(|(side, (_, title))| {
                let id = self.terminals[side];
                div().flex().flex_col().gap_1().p_2().border_1().border_color(rgb(0xd0d8e3))
                    .child(label(format!("port-terminal-draft-{side}"), format!("{title} · {}", self.name(id))))
                    .when_some(id, |row, id| row.child(label(format!("port-terminal-draft-id-{side}"), id.to_string())))
                    .child(div().flex().child(named_control(format!("port-terminal-draft-choose-{side}"), format!("{title} 선택"), 92 + side as isize)
                        .track_focus(&self.side_focus[side]).aria_selected(self.active == Some(side))
                        .on_click(cx.listener(move |view, _, _, cx| view.open_port_terminal_choices(side, cx)))))
            }))
            .when_some(self.active, |panel, side| panel.child(self.choices_panel(side, cx)))
            .when_some(error, |panel, error| panel.child(div().id("port-terminal-draft-error")
                .accessibility_id("port-terminal-draft-error").role(Role::Alert).aria_label(error.to_owned()).child(error.to_owned())))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("port-terminal-draft-apply", if create { "새 포트 적용" } else { "포트 단자 적용" }, 108)
                    .on_click(cx.listener(|view, _, window, cx| view.apply_port_terminal_draft(window, cx))))
                .child(control("port-terminal-draft-cancel", "취소", 109)
                    .on_click(cx.listener(|view, _, window, cx| view.cancel_port_terminal_draft(window, cx)))))
            .on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
                if committed && event.keystroke.key == "escape"
                {
                    if !view.cancel_port_terminal_pick(window, cx)
                    {
                        view.cancel_port_terminal_draft(window, cx);
                    }
                    cx.stop_propagation();
                }
            }))
    }

    fn choices_panel(&self, side: usize, cx: &mut Context<Workspace>) -> gpui::Stateful<Div>
    {
        let end = (self.offset + PAGE_SIZE).min(self.choices.len());
        let title = TERMINALS[side].1;
        div().id("port-terminal-candidates").accessibility_id("port-terminal-candidates").role(Role::Group)
            .aria_label(format!("{title} 후보")).flex().flex_col().gap_1()
            .child(div().flex().flex_wrap().gap_2()
                .child(control("port-terminal-pick-on-board", "도면에서 선택", 94)
                    .on_click(cx.listener(|view, _, window, cx| view.begin_port_terminal_pick(window, cx))))
                .when(self.drawing_pick, |row| row.child(control("port-terminal-pick-cancel", "도면 선택 취소", 95)
                    .on_click(cx.listener(|view, _, window, cx| {
                        view.cancel_port_terminal_pick(window, cx);
                    })))))
            .when(self.drawing_pick, |panel| panel.child(label("port-terminal-pick-hint",
                format!("도면에서 {title}에 연결할 도체를 고르십시오."))))
            .when(self.choices.is_empty(), |panel| panel.child(label("port-terminal-candidates-empty", "선택할 도체가 없습니다.".to_owned())))
            .when(!self.choices.is_empty(), |panel| panel.child(label("port-terminal-candidates-page",
                format!("{}~{end} / {}개", self.offset + 1, self.choices.len()))))
            .child(div().flex().flex_wrap().gap_2()
                .when(self.offset > 0, |row| row.child(control("port-terminal-candidates-previous", "이전 도체", 96)
                    .track_focus(&self.previous)
                    .on_click(cx.listener(|view, _, window, cx| view.page_port_terminal_choices(false, window, cx)))))
                .when(end < self.choices.len(), |row| row.child(control("port-terminal-candidates-next", "다음 도체", 97)
                    .track_focus(&self.next)
                    .on_click(cx.listener(|view, _, window, cx| view.page_port_terminal_choices(true, window, cx))))))
            .children(self.choices[self.offset..end].iter().enumerate().map(|(index, (id, name))| {
                let id = *id;
                let chosen = self.terminals[side] == Some(id);
                named_control(format!("port-terminal-candidate-{id}"), name.clone(), 98 + index as isize)
                    .aria_label(format!("{title} 후보 · {name} · {id}")).aria_selected(chosen)
                    .when(chosen, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, window, cx| view.select_port_terminal(id, window, cx)))
            }))
    }
}

impl Workspace
{
    /// @brief 공용 편집의 초기값에 안정 ID를 부여하고 같은 양단 선택에서 새 포트를 연다.
    pub(super) fn begin_new_port(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.port_view
        {
            let result = (|| {
                let revision = uuid(&view.report["revision_id"]).ok_or(Error::Integrity("포트의 저장 개정이 없습니다."))?;
                let new_port = self.project.desktop_new_port(revision, Uuid::new_v4())?;
                TerminalDraft::new(&new_port, revision, true, cx)
            })();
            match result
            {
                Ok(draft) =>
                {
                    if let Some(name) = &draft.new_name
                    {
                        name.focus(window, cx);
                    }
                    view.terminal_draft = Some(draft);
                    view.from_preflight = false;
                    view.error = None;
                    self.scroll.set_offset(Default::default());
                }
                Err(error) => view.error = Some(error.to_string()),
            }
            cx.notify();
        }
    }

    pub(super) fn begin_port_terminal_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.port_view
        {
            let result = (|| {
                let revision = uuid(&view.report["revision_id"]).ok_or(Error::Integrity("포트의 저장 개정이 없습니다."))?;
                if revision != self.project.head() || revision != self.project.saved_revision()
                {
                    return Err(Error::Conflict("현재 개정을 저장한 뒤 포트 단자를 편집하십시오."));
                }
                let port = rows(&view.report["ports"]).iter().find(|port| uuid(&port["id"]) == view.selected)
                    .ok_or(Error::Conflict("편집할 포트를 선택하십시오."))?;
                TerminalDraft::new(port, revision, false, cx)
            })();
            match result
            {
                Ok(draft) =>
                {
                    draft.side_focus[0].focus(window, cx);
                    view.terminal_draft = Some(draft);
                    view.from_preflight = false;
                    view.error = None;
                    self.scroll.set_offset(Default::default());
                }
                Err(error) => view.error = Some(error.to_string()),
            }
            cx.notify();
        }
    }

    fn open_port_terminal_choices(&mut self, side: usize, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.port_view
        {
            if let Some(draft) = &mut view.terminal_draft
            {
                draft.active = Some(side);
                draft.drawing_pick = false;
                let current = draft.choices.iter().position(|(id, _)| Some(*id) == draft.terminals[side]).unwrap_or_default();
                draft.offset = (current / PAGE_SIZE) * PAGE_SIZE;
                view.error = None;
                cx.notify();
            }
        }
    }

    fn select_port_terminal(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.port_view
        {
            if let Some(draft) = &mut view.terminal_draft
            {
                if let Some(side) = draft.active.take()
                {
                    draft.terminals[side] = Some(id);
                    draft.drawing_pick = false;
                    view.error = None;
                    draft.side_focus[side].focus(window, cx);
                    cx.notify();
                }
            }
        }
    }

    fn begin_port_terminal_pick(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.port_view.as_mut().and_then(|view| view.terminal_draft.as_mut())
        {
            draft.drawing_pick = draft.active.is_some();
            self.scroll.scroll_to_top_of_item(3);
            if let Some(focus) = &self.board_edit.focus
            {
                focus.focus(window, cx);
            }
            cx.notify();
        }
    }

    /// @brief 도면 클릭은 선택 중인 한쪽 단자 초안만 갱신한다.
    pub(in crate::workspace) fn pick_port_terminal_at(&mut self, point: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        let pending = self.port_view.as_ref().and_then(|view| view.terminal_draft.as_ref())
            .filter(|draft| draft.drawing_pick);
        let Some(draft) = pending else
        {
            return false;
        };
        let selected = self.board_bounds.get().and_then(|bounds| {
            let projection = self.drawing.projection(bounds, self.zoom);
            self.drawing.entity_at(&projection, point, &self.visibility)
        }).filter(|id| draft.choices.iter().any(|(candidate, _)| id == candidate));
        if let Some(id) = selected
        {
            self.select_port_terminal(id, window, cx);
        }
        else if let Some(view) = &mut self.port_view
        {
            view.error = Some("도면에 표시된 단자 도체를 선택하십시오.".to_owned());
            cx.notify();
        }
        true
    }

    pub(in crate::workspace) fn cancel_port_terminal_pick(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool
    {
        let Some(view) = &mut self.port_view else
        {
            return false;
        };
        if let Some(draft) = view.terminal_draft.as_mut().filter(|draft| draft.drawing_pick)
        {
            draft.drawing_pick = false;
            view.error = None;
            if let Some(side) = draft.active
            {
                draft.side_focus[side].focus(window, cx);
            }
            self.scroll.set_offset(Default::default());
            cx.notify();
            true
        }
        else
        {
            false
        }
    }

    fn page_port_terminal_choices(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.port_view.as_mut().and_then(|view| view.terminal_draft.as_mut())
        {
            let count = draft.choices.len();
            if forward && draft.offset + PAGE_SIZE < count
            {
                draft.offset += PAGE_SIZE;
            }
            if !forward
            {
                draft.offset = draft.offset.saturating_sub(PAGE_SIZE);
            }
            if draft.offset == 0
            {
                draft.next.focus(window, cx);
            }
            else if draft.offset + PAGE_SIZE >= count
            {
                draft.previous.focus(window, cx);
            }
            cx.notify();
        }
    }

    fn apply_port_terminal_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.port_view.as_ref().and_then(|view| view.terminal_draft.as_ref())
        {
            let (revision, id, command) = (draft.revision, draft.port, draft.command);
            let values = draft.values(cx);
            if draft.new_name.is_some()
            {
                let result = values.and_then(|values| self.project.apply_desktop_new_port(revision, id, command, &values));
                self.finish_port_apply(result, Some(id), window, cx);
            }
            else
            {
                self.apply_port_changes(revision, id, command, values, window, cx);
            }
        }
    }

    fn cancel_port_terminal_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.port_view
        {
            let create = view.terminal_draft.take().is_some_and(|draft| draft.new_name.is_some());
            view.error = None;
            if view.from_preflight
            {
                view.from_preflight = false;
                view.preflight.input_focus.focus(window, cx);
                self.scroll.scroll_to_bottom();
            }
            else
            {
                let focus = if create { &view.create_focus } else { &view.terminal_focus };
                focus.focus(window, cx);
                self.scroll.set_offset(Default::default());
            }
            cx.notify();
        }
    }
}

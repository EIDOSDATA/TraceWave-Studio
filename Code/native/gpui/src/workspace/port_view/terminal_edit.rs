//! @brief 저장 포트의 양단을 안정 ID로 고르고 도면 선택을 같은 초안에 반영한다.

use super::FocusTarget;
use super::{Workspace, control, field, label, named_control, rows, section_title, text, uuid};
use super::edit::Input;
use gpui::{Context, Div, KeyDownEvent, Pixels, Point, Role, Window, div, prelude::*, rgb};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

mod actions;
mod candidates;
mod departure;
mod panel;
#[cfg(test)]
mod tests;

use actions::Action;

const PAGE_SIZE: usize = 8;
const TERMINALS: [(&str, &str); 2] = [
    ("positive_geometry_id", "신호 단자"), ("reference_geometry_id", "반환 단자"),
];

pub(super) struct TerminalDraft
{
    port: Uuid,
    revision: Uuid,
    command: Uuid,
    generation: Uuid,
    rejected: Option<usize>,
    name_focus: Option<FocusTarget>,
    name: String,
    new_name: Option<Input>,
    original: [Option<Uuid>; 2],
    terminals: [Option<Uuid>; 2],
    choices: Vec<(Uuid, String)>,
    active: Option<usize>,
    drawing_pick: bool,
    offset: usize,
    side_focus: [FocusTarget; 2],
    previous: FocusTarget,
    next: FocusTarget,
    candidates: [FocusTarget; PAGE_SIZE],
}

impl super::PortView
{
    /// @brief 화면에만 필요한 단자 ID를 제공하고 설계에서 선택한 도체와 저장 개정은 바꾸지 않는다.
    pub(in crate::workspace) fn draft_terminals(&self) -> Option<[Option<Uuid>; 2]>
    {
        self.terminal_draft.as_ref().map(|draft| draft.terminals)
    }
}

impl TerminalDraft
{
    /// @brief 새 급전의 이름 입력은 기존 급전 단자 편집과 다른 진입 단추로 돌아간다.
    pub(super) fn creating(&self) -> bool
    {
        self.new_name.is_some()
    }

    /// @brief 이름과 단자의 원본을 별도로 보관하고 단자 편집과 같은 패널에서 초점을 추적한다.
    fn new(port: &Value, revision: Uuid, create: bool, window: &mut Window, cx: &mut Context<Workspace>) -> Result<Self>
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
        let name_focus = new_name.as_ref().map(|input|
        {
            let handle = input.render().read(cx).focus.clone();
            FocusTarget::observe(handle, window, cx, |view, window|
            {
                view.inspection_scroll(window.viewport_size().width).unwrap_or(&view.scroll)
            })
        });
        Ok(Self
        {
            port: id, revision, command: Uuid::new_v4(), name, new_name, name_focus,
            generation: Uuid::new_v4(), rejected: None,
            original: terminals, terminals, choices, active: None, drawing_pick: false, offset: 0,
            side_focus: [92, 93].map(|order| FocusTarget::port(order, window, cx)),
            previous: FocusTarget::port(96, window, cx), next: FocusTarget::port(97, window, cx),
            candidates: std::array::from_fn(|i| FocusTarget::port(98 + i as isize, window, cx)),
        })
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
}

impl Workspace
{
    /// @brief 공용 편집의 초기값에 안정 ID를 부여하고 같은 양단 선택에서 새 포트를 연다.
    pub(super) fn begin_new_port(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.has_input_review()
        {
            return;
        }
        if let Some(view) = self.port_view.as_mut().filter(|view| !view.editing())
        {
            let result = (|| {
                let revision = uuid(&view.report["revision_id"]).ok_or(Error::Integrity("포트의 저장 개정이 없습니다."))?;
                let new_port = self.project.desktop_new_port(revision, Uuid::new_v4())?;
                TerminalDraft::new(&new_port, revision, true, window, cx)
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
        self.begin_port_terminal_draft_at(0, window, cx);
    }

    /// @brief 저장한 급전 진단의 실제 신호 또는 반환 단자에서 시작한다.
    pub(super) fn begin_port_terminal_draft_at(&mut self, side: usize, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.has_input_review()
        {
            return;
        }
        if let Some(view) = self.port_view.as_mut().filter(|view| !view.editing())
        {
            let result = (|| {
                let revision = uuid(&view.report["revision_id"]).ok_or(Error::Integrity("포트의 저장 개정이 없습니다."))?;
                if revision != self.project.head() || revision != self.project.saved_revision()
                {
                    return Err(Error::Conflict("현재 개정을 저장한 뒤 포트 단자를 편집하십시오."));
                }
                let port = rows(&view.report["ports"]).iter().find(|port| uuid(&port["id"]) == view.selected)
                    .ok_or(Error::Conflict("편집할 포트를 선택하십시오."))?;
                TerminalDraft::new(port, revision, false, window, cx)
            })();
            match result
            {
                Ok(draft) =>
                {
                    draft.side_focus[side].focus(window, cx);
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

    fn select_port_terminal(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.port_view
        {
            if let Some(draft) = &mut view.terminal_draft
            {
                if let Some(side) = draft.active.take()
                {
                    draft.renew_controls();
                    draft.rejected = None;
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
            self.scroll_to_design(cx);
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
            let projection = self.viewport.projection(&self.drawing, bounds);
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
            draft.renew_controls();
            draft.drawing_pick = false;
            view.error = None;
            if let Some(side) = draft.active.take()
            {
                draft.side_focus[side].focus(window, cx);
            }
            cx.notify();
            true
        }
        else
        {
            false
        }
    }

    /// @brief 이탈 확인에서도 같은 명령과 기준 개정으로 신규 또는 기존 급전의 변경을 적용한다.
    pub(super) fn apply_port_terminal_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.port_view.as_ref().and_then(|view| view.terminal_draft.as_ref())
        {
            let (revision, id, command) = (draft.revision, draft.port, draft.command);
            let values = draft.values(cx);
            if draft.new_name.is_some()
            {
                let result = values.and_then(|values| self.project.apply_desktop_new_port(revision, id, command, &values));
                self.finish_port_apply(result, id, window, cx);
            }
            else
            {
                self.apply_port_changes(revision, id, command, values, window, cx);
            }
        }
    }
}

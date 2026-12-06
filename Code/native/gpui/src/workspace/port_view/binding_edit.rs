//! @brief 급전 수량의 편집 계약에 있는 같은 차원 매개변수를 연결한다.

use super::{QUANTITIES, Workspace, control, field, label, named_control, rows, section_title, text, uuid};
use super::region_edit::COORDINATES;
use gpui::{Context, Div, FocusHandle, KeyDownEvent, Role, Window, div, prelude::*, rgb};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use tracewave_core::{Error, Result};
use uuid::Uuid;

const PAGE: usize = 8;

type Choice = (Uuid, String);

struct Quantity
{
    key: &'static str,
    title: &'static str,
    value: String,
    unit: String,
    original: Option<Uuid>,
    choices: Vec<Choice>,
}

impl Quantity
{
    fn new(port: &Value, key: &'static str, title: &'static str) -> Self
    {
        let path = format!("{key}.parameter_id");
        let descriptor = rows(&port["fields"]).iter().find(|field| field["key"] == path);
        let choices = descriptor.into_iter().flat_map(|field| rows(&field["choices"])).filter_map(|choice| {
            Some((uuid(&choice["value"])?, choice["label"].as_str()?.to_owned()))
        }).collect();
        Self {
            key, title, value: field(port, &format!("{key}.value")).as_str().unwrap_or_default().to_owned(),
            unit: text(field(port, &format!("{key}.unit"))).to_owned(), original: uuid(field(port, &path)), choices,
        }
    }

    fn display(&self) -> String
    {
        if self.value.is_empty()
        {
            return "미정".to_owned();
        }
        format!("{} {}", self.value, self.unit)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Change
{
    Bind(Uuid),
    Detach,
}

pub(super) struct BindingDraft
{
    id: Uuid,
    revision: Uuid,
    command: Uuid,
    name: String,
    quantities: Vec<Quantity>,
    active: usize,
    changes: BTreeMap<usize, Change>,
    offset: usize,
    input_focus: Vec<FocusHandle>,
    previous: FocusHandle,
    next: FocusHandle,
}

impl BindingDraft
{
    fn new(port: &Value, revision: Uuid, key: Option<&str>, cx: &mut Context<Workspace>) -> Result<Self>
    {
        let id = uuid(&port["id"]).ok_or(Error::Integrity("편집할 포트의 ID가 없습니다."))?;
        let quantities: Vec<_> = QUANTITIES.into_iter().chain(COORDINATES.map(|(key, _, title)| (key, title)))
            .map(|(key, title)| Quantity::new(port, key, title)).collect();
        let active = key.and_then(|key| quantities.iter().position(|quantity| quantity.key == key)).unwrap_or_default();
        let input_focus = (0..quantities.len()).map(|i| cx.focus_handle().tab_index(92 + i as isize).tab_stop(true)).collect();
        let mut draft = Self {
            id, revision, command: Uuid::new_v4(), name: text(&port["name"]).to_owned(), quantities, active: 0,
            changes: BTreeMap::new(), offset: 0, input_focus, previous: cx.focus_handle().tab_index(101).tab_stop(true),
            next: cx.focus_handle().tab_index(102).tab_stop(true),
        };
        draft.select_quantity(active);
        Ok(draft)
    }

    fn select_quantity(&mut self, index: usize)
    {
        self.active = index;
        let quantity = &self.quantities[index];
        let chosen = self.referenced_parameter(index);
        let current = quantity.choices.iter().position(|(id, _)| Some(*id) == chosen).unwrap_or_default();
        self.offset = current / PAGE * PAGE;
    }

    fn referenced_parameter(&self, index: usize) -> Option<Uuid>
    {
        match self.changes.get(&index)
        {
            Some(Change::Bind(id)) => Some(*id),
            Some(Change::Detach) => None,
            None => self.quantities[index].original,
        }
    }

    fn values(&self) -> Result<Value>
    {
        let mut values = Map::new();
        for (&index, change) in &self.changes
        {
            let quantity = &self.quantities[index];
            let key = quantity.key;
            let mode = match change
            {
                Change::Bind(id) =>
                {
                    values.insert(format!("{key}.parameter_id"), json!(id));
                    "parameter"
                }
                Change::Detach if quantity.value.is_empty() => "missing",
                Change::Detach =>
                {
                    values.insert(format!("{key}.value"), json!(quantity.value));
                    "value"
                }
            };
            values.insert(format!("{key}.mode"), json!(mode));
        }
        if values.is_empty()
        {
            return Err(Error::Conflict("연결하거나 해제할 매개변수 참조를 선택하십시오."));
        }
        Ok(Value::Object(values))
    }

    pub(super) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        let quantity = &self.quantities[self.active];
        let context = quantity.original.map_or("직접 수량".to_owned(), |id| format!("저장 매개변수 {id}"));
        let detach = if quantity.value.is_empty() { "미정으로 참조 해제" } else { "현재 값으로 참조 해제" };
        let chosen = self.referenced_parameter(self.active);
        let end = (self.offset + PAGE).min(quantity.choices.len());
        div().w_full().min_w_0().flex().flex_col().gap_2().p_2().border_1().border_color(rgb(0xd0d8e3))
            .child(section_title("급전 매개변수 연결"))
            .child(label("port-binding-draft-identity", format!("{} · {}", self.name, self.id)))
            .child(div().flex().flex_wrap().gap_1().children(self.quantities.iter().enumerate().map(|(index, entry)| {
                named_control(format!("port-binding-field-{index}"), entry.title, 92 + index as isize)
                    .track_focus(&self.input_focus[index]).aria_selected(self.active == index)
                    .when(self.active == index, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if let Some(draft) = view.port_view.as_mut().and_then(|view| view.binding_draft.as_mut())
                        {
                            draft.select_quantity(index);
                            cx.notify();
                        }
                    }))
            })))
            .child(label("port-binding-current", format!("{} · {} · {context}", quantity.title, quantity.display())))
            .when(!self.changes.is_empty(), |panel| panel.child(label("port-binding-pending",
                format!("적용할 수량 {}개", self.changes.len()))))
            .when(quantity.choices.is_empty(), |panel| panel.child(label("port-binding-no-choices", "같은 차원의 저장 매개변수가 없습니다.".to_owned())))
            .when(!quantity.choices.is_empty(), |panel| panel.child(div().flex().flex_wrap().gap_2()
                .child(label("port-binding-page", format!("{}~{end} / {}개", self.offset + 1, quantity.choices.len())))
                .when(self.offset > 0, |line| line.child(control("port-binding-previous", "이전 매개변수", 101)
                    .track_focus(&self.previous).on_click(cx.listener(|view, _, window, cx| view.page_port_binding(false, window, cx)))))
                .when(end < quantity.choices.len(), |line| line.child(control("port-binding-next", "다음 매개변수", 102)
                    .track_focus(&self.next).on_click(cx.listener(|view, _, window, cx| view.page_port_binding(true, window, cx)))))))
            .children(quantity.choices[self.offset..end].iter().enumerate().map(|(index, (id, name))| {
                let id = *id;
                named_control(format!("port-binding-choice-{id}"), name.clone(), 103 + index as isize)
                    .aria_label(format!("{} 매개변수 · {name} · {id}", quantity.title)).aria_selected(Some(id) == chosen)
                    .when(Some(id) == chosen, |choice| choice.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, _, cx| view.choose_port_binding(Change::Bind(id), cx)))
            }))
            .when(quantity.original.is_some(), |panel| panel.child(div().flex().child(control("port-binding-detach", detach, 111)
                .aria_selected(self.changes.get(&self.active) == Some(&Change::Detach))
                .on_click(cx.listener(|view, _, _, cx| view.choose_port_binding(Change::Detach, cx))))))
            .when_some(error, |panel, error| panel.child(div().id("port-binding-error").accessibility_id("port-binding-error")
                .role(Role::Alert).aria_label(error.to_owned()).child(error.to_owned())))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("port-binding-apply", "매개변수 연결 적용", 112)
                    .on_click(cx.listener(|view, _, window, cx| view.apply_port_binding(window, cx))))
                .child(control("port-binding-cancel", "취소", 113)
                    .on_click(cx.listener(|view, _, window, cx| view.cancel_port_binding(window, cx)))))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape"
                {
                    view.cancel_port_binding(window, cx);
                    cx.stop_propagation();
                }
            }))
    }
}

impl Workspace
{
    /// @brief 같은 저장 개정의 수량을 열고 진단이 있으면 해당 수량의 참조에 초점을 둔다.
    pub(super) fn begin_port_binding(&mut self, key: Option<&str>, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.port_view
        {
            let result = (|| {
                let revision = uuid(&view.report["revision_id"]).ok_or(Error::Integrity("포트의 저장 개정이 없습니다."))?;
                if revision != self.project.head() || revision != self.project.saved_revision()
                {
                    return Err(Error::Conflict("현재 개정을 저장한 뒤 급전의 매개변수를 연결하십시오."));
                }
                let port = rows(&view.report["ports"]).iter().find(|port| uuid(&port["id"]) == view.selected)
                    .ok_or(Error::Conflict("편집할 포트를 선택하십시오."))?;
                BindingDraft::new(port, revision, key, cx)
            })();
            match result
            {
                Ok(draft) =>
                {
                    draft.input_focus[draft.active].focus(window, cx);
                    view.binding_draft = Some(draft);
                    view.from_preflight = false;
                    view.error = None;
                    self.scroll.set_offset(Default::default());
                }
                Err(error) => view.error = Some(error.to_string()),
            }
            cx.notify();
        }
    }

    fn choose_port_binding(&mut self, change: Change, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.port_view
        {
            if let Some(draft) = &mut view.binding_draft
            {
                let original = draft.quantities[draft.active].original;
                if matches!(change, Change::Bind(id) if Some(id) == original)
                {
                    draft.changes.remove(&draft.active);
                }
                else
                {
                    draft.changes.insert(draft.active, change);
                }
                view.error = None;
                cx.notify();
            }
        }
    }

    fn page_port_binding(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.port_view.as_mut().and_then(|view| view.binding_draft.as_mut())
        {
            let count = draft.quantities[draft.active].choices.len();
            if forward && draft.offset + PAGE < count
            {
                draft.offset += PAGE;
            }
            if !forward
            {
                draft.offset = draft.offset.saturating_sub(PAGE);
            }
            if draft.offset == 0
            {
                draft.next.focus(window, cx);
            }
            else if draft.offset + PAGE >= count
            {
                draft.previous.focus(window, cx);
            }
            cx.notify();
        }
    }

    fn apply_port_binding(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(draft) = self.port_view.as_ref().and_then(|view| view.binding_draft.as_ref())
        {
            self.apply_port_changes(draft.revision, draft.id, draft.command, draft.values(), window, cx);
        }
    }

    fn cancel_port_binding(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.port_view
        {
            view.binding_draft = None;
            view.error = None;
            if view.from_preflight
            {
                view.from_preflight = false;
                view.preflight.input_focus.focus(window, cx);
                self.scroll.scroll_to_bottom();
            }
            else
            {
                view.binding_focus.focus(window, cx);
                self.scroll.set_offset(Default::default());
            }
            cx.notify();
        }
    }
}

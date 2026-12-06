//! @brief 급전과 명시 간극에 적용할 국부 격자의 목표 폭과 우선순위를 편집한다.

use super::{Workspace, control, label, section_title, text, uuid};
use crate::{note::Note, workspace::named_control};
use gpui::{Context, Div, Entity, FocusHandle, Role, ScrollAnchor, ScrollHandle, Stateful, Window, div, prelude::*, px, rgb};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

mod gap;
use gap::GapTarget;

const AXES: [(&str, &str); 3] = [("x", "X"), ("y", "Y"), ("z", "Z")];
const FIELD_PREFIX: &str = "settings.local_mesh";

pub(super) struct LocalMeshDraft
{
    saved: Vec<Value>,
    ports: Vec<(Uuid, String)>,
    edit: Option<RuleDraft>,
    add_focus: FocusHandle,
    add_gap_focus: FocusHandle,
    edit_focus: Vec<FocusHandle>,
    anchor: ScrollAnchor,
}

struct RuleDraft
{
    index: usize,
    target: RuleTarget,
    widths: [Entity<Note>; 3],
    priority: Entity<Note>,
}

enum RuleTarget
{
    Port { selected: Option<Uuid>, choices: Vec<FocusHandle> },
    Gap(GapTarget),
}

impl LocalMeshDraft
{
    pub(super) fn new(saved: &[Value], targets: &[Value], scroll: ScrollHandle, cx: &mut Context<Workspace>) -> Self
    {
        let ports = targets.iter().filter(|target| target["kind"] == "port")
            .filter_map(|target| Some((uuid(&target["id"])?, text(&target["name"]).to_owned()))).collect();
        let edit_focus = (0..saved.len()).map(|index| cx.focus_handle().tab_index(62 + index as isize).tab_stop(true)).collect();
        Self { saved: saved.to_vec(), ports, edit: None, add_focus: cx.focus_handle().tab_index(60).tab_stop(true),
            add_gap_focus: cx.focus_handle().tab_index(61).tab_stop(true), edit_focus, anchor: ScrollAnchor::for_handle(scroll) }
    }

    /// @brief 편집한 규칙만 바꾸고 다른 종류와 사용자가 저장한 원문을 그대로 보낸다.
    pub(super) fn changed_rules(&self, cx: &Context<Workspace>) -> Result<Option<Vec<Value>>>
    {
        let Some(edit) = &self.edit else
        {
            return Ok(None);
        };
        let mut result = self.saved.clone();
        let previous = result.get(edit.index).unwrap_or(&Value::Null);
        let value = edit.value(previous, cx)?;
        if edit.index == result.len()
        {
            result.push(value);
        }
        else
        {
            result[edit.index] = value;
        }
        Ok(Some(result))
    }

    pub(super) fn is_editing(&self) -> bool
    {
        self.edit.is_some()
    }

    pub(super) fn composing(&self, cx: &Context<Workspace>) -> bool
    {
        self.edit.as_ref().is_some_and(|edit| matches!(&edit.target, RuleTarget::Gap(gap) if gap.composing(cx))
            || edit.widths.iter().chain(std::iter::once(&edit.priority)).any(|input| input.read(cx).committed_value().is_none()))
    }

    pub(super) fn focus_error(&self, path: &str, window: &mut Window, cx: &mut Context<Workspace>)
    {
        let Some(edit) = &self.edit else
        {
            return;
        };
        if !path.starts_with(FIELD_PREFIX)
        {
            return;
        }
        let target_focus = match &edit.target
        {
            RuleTarget::Port { choices, .. } if path.ends_with(".object_id") => choices.first().cloned(),
            RuleTarget::Gap(gap) => gap.focus_error(path, cx),
            _ => None,
        };
        let focus = if target_focus.is_some()
        {
            target_focus
        }
        else if path.ends_with(".priority")
        {
            Some(edit.priority.read(cx).focus.clone())
        }
        else
        {
            let axis = AXES.iter().position(|(axis, _)| path.ends_with(&format!(".max_cell_mm.{axis}"))).unwrap_or_default();
            Some(edit.widths[axis].read(cx).focus.clone())
        };
        self.anchor.scroll_to(window, cx);
        if let Some(focus) = focus
        {
            focus.focus(window, cx);
        }
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let pane = div().id("solver-local-mesh-anchor").anchor_scroll(Some(self.anchor.clone()))
            .flex().flex_col().gap_2().child(section_title("국부 격자"));
        if let Some(edit) = &self.edit
        {
            return pane.child(edit.render(&self.ports, cx));
        }
        pane.child(div().flex().flex_wrap().gap_2().children(self.saved.iter().enumerate().map(|(index, rule)| {
            let target = match rule["kind"].as_str()
            {
                Some("port") =>
                {
                    let id = uuid(&rule["object_id"]);
                    self.ports.iter().find(|(key, _)| Some(*key) == id).map_or(text(&rule["object_id"]), |(_, label)| label)
                }
                Some("gap") => text(&rule["name"]),
                _ => text(&rule["object_id"]),
            };
            let width = AXES.iter().filter(|(axis, _)| rule["max_cell_mm"][axis].is_number())
                .map(|(axis, title)| format!("{title} {} mm", rule["max_cell_mm"][axis])).collect::<Vec<_>>().join(", ");
            let summary = format!("{target} · {width} · 우선순위 {}", rule["priority"]);
            let gap = rule["kind"] == "gap";
            let editable = gap || (rule["kind"] == "port" && !self.ports.is_empty());
            div().when(editable, |item| item.child(named_control(format!("solver-local-mesh-edit-{index}"), summary.clone(), 62 + index as isize)
                .track_focus(&self.edit_focus[index]).on_click(cx.listener(move |view, _, window, cx|
                    view.open_local_rule(Some(index), gap, window, cx)))))
                .when(!editable, |item| item.child(label(format!("solver-local-mesh-source-{index}"), summary)))
        })))
        .when(self.saved.len() < 16, |pane| pane.child(div().flex().flex_wrap().gap_2()
            .when(!self.ports.is_empty(), |buttons| buttons.child(control("solver-local-mesh-add", "급전 규칙 추가", 60)
                .track_focus(&self.add_focus).on_click(cx.listener(|view, _, window, cx| view.open_local_rule(None, false, window, cx)))))
            .child(control("solver-local-gap-add", "명시 간극 추가", 61).track_focus(&self.add_gap_focus)
                .on_click(cx.listener(|view, _, window, cx| view.open_local_rule(None, true, window, cx))))))
    }
}

fn issue(index: usize, message: &'static str, field: &str) -> Error
{
    let path = format!("{FIELD_PREFIX}[{index}].{field}");
    Error::Diagnostic { code: "E_SCHEMA", message, details: json!({"field_path":path}) }
}

impl RuleDraft
{
    fn new(index: usize, previous: &Value, target: RuleTarget, cx: &mut Context<Workspace>) -> Self
    {
        let widths = std::array::from_fn(|index| {
            let (axis, title) = AXES[index];
            let stored = &previous["max_cell_mm"][axis];
            let value = if stored.is_number() { stored.to_string() } else { String::new() };
            cx.new(|cx| Note::new(format!("solver-local-width-{axis}"), format!("{title} 목표 폭 (mm)"), cx)
                .with_tab_index(75 + index as isize).with_value(value))
        });
        let old_priority = previous["priority"].as_u64().unwrap_or(0);
        let priority = cx.new(|cx| Note::new("solver-local-priority", "우선순위", cx).with_tab_index(78).with_value(old_priority.to_string()));
        Self { index, target, widths, priority }
    }

    fn value(&self, previous: &Value, cx: &Context<Workspace>) -> Result<Value>
    {
        let error = |message: &'static str, field: &str| issue(self.index, message, field);
        let mut fields = match &self.target
        {
            RuleTarget::Port { selected, .. } =>
            {
                let id = selected.ok_or_else(|| error("국부 격자의 급전을 선택하십시오.", "object_id"))?;
                Map::from_iter([("kind".to_owned(), json!("port")), ("object_id".to_owned(), json!(id))])
            }
            RuleTarget::Gap(gap) => gap.fields(self.index, previous, cx)?,
        };
        let priority = self.priority.read(cx).committed_value().and_then(|raw| raw.trim().parse::<u8>().ok())
            .filter(|value| *value <= 100).ok_or_else(|| error("우선순위는 0~100의 정수여야 합니다.", "priority"))?;
        let mut widths = Map::new();
        for ((axis, _), input) in AXES.into_iter().zip(&self.widths)
        {
            let raw = input.read(cx).committed_value().ok_or(Error::Conflict("입력 중인 문자 조합을 완료하십시오."))?.trim();
            if !raw.is_empty()
            {
                let value = raw.parse::<f64>().ok().filter(|value| (0.001..=5.0).contains(value))
                    .ok_or_else(|| error("목표 최대 폭은 0.001~5 mm여야 합니다.", &format!("max_cell_mm.{axis}")))?;
                let old = &previous["max_cell_mm"][axis];
                widths.insert(axis.to_owned(), if old.as_f64() == Some(value) { old.clone() } else { json!(value) });
            }
        }
        if widths.is_empty()
        {
            return Err(error("한 축 이상에서 목표 최대 셀 폭을 입력하십시오.", "max_cell_mm"));
        }
        fields.insert("priority".to_owned(), json!(priority));
        fields.insert("max_cell_mm".to_owned(), Value::Object(widths));
        Ok(Value::Object(fields))
    }

    fn render(&self, ports: &[(Uuid, String)], cx: &mut Context<Workspace>) -> Div
    {
        let target = match &self.target
        {
            RuleTarget::Gap(gap) => gap.render(),
            RuleTarget::Port { selected, choices } => div().flex().flex_wrap().gap_2().children(ports.iter().enumerate().map(|(index, (id, name))| {
                let id = *id;
                let active = *selected == Some(id);
                named_control(format!("solver-local-target-{id}"), name.clone(), 60 + index as isize)
                    .aria_label(format!("급전 {name} · {id}")).role(Role::RadioButton)
                    .track_focus(&choices[index]).aria_selected(active).when(active, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, _, cx| view.set_local_port_target(id, cx)))
            })),
        };
        div().flex().flex_col().gap_2().child(target)
            .child(div().flex().flex_wrap().gap_2().children(self.widths.iter().chain(std::iter::once(&self.priority))
            .map(|input| div().min_w(px(155.)).flex_1().child(input.clone()))))
            .child(div().flex().child(control("solver-local-mesh-cancel", "국부 격자 편집 취소", 79)
                .on_click(cx.listener(|view, _, window, cx| view.cancel_local_rule(window, cx)))))
    }
}

impl Workspace
{
    fn open_local_rule(&mut self, index: Option<usize>, gap: bool, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if let Some(grid) = &mut view.grid_draft
            {
                let local = &mut grid.local;
                let slot = index.unwrap_or(local.saved.len());
                let previous = local.saved.get(slot).unwrap_or(&Value::Null);
                let target = if gap
                {
                    RuleTarget::Gap(GapTarget::new(previous, cx))
                }
                else
                {
                    let choices = (0..local.ports.len()).map(|index| cx.focus_handle().tab_index(60 + index as isize).tab_stop(true)).collect();
                    RuleTarget::Port { selected: uuid(&previous["object_id"]), choices }
                };
                let edit = RuleDraft::new(slot, previous, target, cx);
                let focus = match &edit.target
                {
                    RuleTarget::Gap(gap) => Some(gap.name_focus(cx)),
                    RuleTarget::Port { selected: Some(_), .. } => Some(edit.widths[0].read(cx).focus.clone()),
                    RuleTarget::Port { choices, .. } => choices.first().cloned(),
                };
                local.edit = Some(edit);
                local.anchor.scroll_to(window, cx);
                if let Some(focus) = focus
                {
                    focus.focus(window, cx);
                }
                view.error = None;
                cx.notify();
            }
        }
    }

    pub(super) fn cancel_local_rule(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if let Some(grid) = &mut view.grid_draft
            {
                if let Some(edit) = grid.local.edit.take()
                {
                    let add = if matches!(edit.target, RuleTarget::Gap(_)) { &grid.local.add_gap_focus } else { &grid.local.add_focus };
                    grid.local.edit_focus.get(edit.index).unwrap_or(add).focus(window, cx);
                }
                view.error = None;
                cx.notify();
            }
        }
    }

    fn set_local_port_target(&mut self, target: Uuid, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if let Some(RuleTarget::Port { selected, .. }) = view.grid_draft.as_mut().and_then(|grid| grid.local.edit.as_mut())
                .map(|edit| &mut edit.target)
            {
                *selected = Some(target);
                view.error = None;
                cx.notify();
            }
        }
    }
}

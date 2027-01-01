//! @brief 급전과 명시 간극에 적용할 국부 격자의 목표 폭과 우선순위를 편집한다.

use super::{Workspace, control, label, section_title, text, uuid};
use crate::{note::Note, workspace::{FocusTarget, named_control}};
use gpui::{Context, Div, Entity, FocusHandle, ScrollAnchor, ScrollHandle, Stateful, Window, div, prelude::*, px};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};
mod gap;
mod object;
mod review;
use gap::GapTarget;
use object::{ObjectDraft, ObjectKind};

const AXES: [(&str, &str); 3] = [("x", "X"), ("y", "Y"), ("z", "Z")];
const FIELD_PREFIX: &str = "settings.local_mesh";

pub(super) struct LocalMeshDraft
{
    saved: Vec<Value>,
    targets: Vec<Value>,
    edit: Option<RuleDraft>,
    add_object_focus: [FocusHandle; ObjectKind::ALL.len()],
    add_gap_focus: FocusHandle,
    edit_focus: Vec<FocusHandle>,
    anchor: ScrollAnchor,
    scroll: ScrollHandle,
}

struct RuleDraft
{
    index: usize,
    target: RuleTarget,
    widths: [Entity<Note>; 3],
    priority: Entity<Note>,
    quantity_focus: [FocusTarget; 4],
}

enum RuleTarget
{
    Object(ObjectDraft),
    Gap(GapTarget),
}

impl LocalMeshDraft
{
    pub(super) fn new(saved: &[Value], targets: &[Value], scroll: ScrollHandle, cx: &mut Context<Workspace>) -> Self
    {
        let edit_focus = (0..saved.len()).map(|index| cx.focus_handle().tab_index(64 + index as isize).tab_stop(true)).collect();
        let add_object_focus = std::array::from_fn(|index| cx.focus_handle().tab_index(60 + index as isize).tab_stop(true));
        Self { saved: saved.to_vec(), targets: targets.to_vec(), edit: None, add_object_focus,
            add_gap_focus: cx.focus_handle().tab_index(63).tab_stop(true), edit_focus, anchor: ScrollAnchor::for_handle(scroll.clone()), scroll }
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

    /// @brief 편집 중인 규칙에 실제 변경이나 조합 중인 문자가 있을 때만 이탈 확인에 포함한다.
    pub(super) fn review_changes(
        &self, rows: &mut Vec<crate::workspace::input_review::Comparison>, cx: &Context<Workspace>,
    ) -> Option<FocusHandle>
    {
        let edit = self.edit.as_ref()?;
        let previous = self.saved.get(edit.index);
        edit.review(previous, rows, cx)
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
            RuleTarget::Object(target) if path.ends_with(".object_id") || path.ends_with(".opening_sha256") => target.choice_focus(),
            RuleTarget::Gap(gap) => gap.focus_error(path, cx),
            _ => None,
        };
        if let Some(focus) = target_focus
        {
            if matches!(&edit.target, RuleTarget::Object(_))
            {
                self.anchor.scroll_to(window, cx);
            }
            focus.focus(window, cx);
            return;
        }
        // 고정 명령줄에 진단이 나타난 다음 배치에서 폭 또는 우선순위 입력란 전체를 드러낸다.
        let index = if path.ends_with(".priority")
        {
            AXES.len()
        }
        else
        {
            AXES.iter().position(|(axis, _)| path.ends_with(&format!(".max_cell_mm.{axis}"))).unwrap_or_default()
        };
        edit.quantity_focus[index].focus_after_layout(&self.scroll, window, cx);
    }

    pub(super) fn render(&self, cx: &mut Context<Workspace>) -> Stateful<Div>
    {
        let pane = div().id("solver-local-mesh-anchor").anchor_scroll(Some(self.anchor.clone()))
            .flex().flex_col().gap_2().child(section_title("국부 격자"));
        let blocked = self.saved.iter().any(|rule| matches!(rule["kind"].as_str(), Some("via" | "surface_opening")))
            || self.edit.as_ref().is_some_and(|edit|
            {
                matches!(&edit.target, RuleTarget::Object(object) if object.kind != ObjectKind::Port)
            });
        let pane = pane.when(blocked, |panel| panel.child(super::unsupported("solver-local-mesh-blocked",
            "비아와 표면층 개구의 국부 규칙은 원본과 설정만 저장합니다. 현재 네이티브 계산은 급전과 명시 간극만 지원합니다.")));
        if let Some(edit) = &self.edit
        {
            return pane.child(edit.render(cx));
        }
        pane.child(div().flex().flex_wrap().gap_2().children(self.saved.iter().enumerate().map(|(index, rule)| {
            let kind = ObjectKind::ALL.into_iter().find(|kind| rule["kind"] == kind.key());
            let gap = rule["kind"] == "gap";
            let target = if gap
            {
                text(&rule["name"])
            }
            else
            {
                self.targets.iter().find(|entry| entry["kind"] == rule["kind"] && entry["id"] == rule["object_id"]
                    && entry["opening_sha256"] == rule["opening_sha256"])
                    .map_or(text(&rule["object_id"]), |entry| text(&entry["name"]))
            };
            let width = AXES.iter().filter(|(axis, _)| rule["max_cell_mm"][axis].is_number())
                .map(|(axis, title)| format!("{title} {} mm", rule["max_cell_mm"][axis])).collect::<Vec<_>>().join(", ");
            let summary = format!("{target} · {width} · 우선순위 {}", rule["priority"]);
            let editable = gap || kind.is_some();
            div().when(editable, |item| item.child(named_control(format!("solver-local-mesh-edit-{index}"), summary.clone(), 64 + index as isize)
                .track_focus(&self.edit_focus[index]).on_click(cx.listener(move |view, _, window, cx|
                    view.open_local_rule(Some(index), kind, window, cx)))))
                .when(!editable, |item| item.child(label(format!("solver-local-mesh-source-{index}"), summary)))
        })))
        .when(self.saved.len() < 16, |pane| pane.child(div().flex().flex_wrap().gap_2()
            .children(ObjectKind::ALL.into_iter().enumerate().filter(|(_, kind)| self.targets.iter().any(|target| target["kind"] == kind.key()))
                .map(|(index, kind)| {
                    let (id, title) = kind.add_title();
                    control(id, title, 60 + index as isize).track_focus(&self.add_object_focus[index])
                        .on_click(cx.listener(move |view, _, window, cx| view.open_local_rule(None, Some(kind), window, cx)))
                }))
            .child(control("solver-local-gap-add", "명시 간극 추가", 63).track_focus(&self.add_gap_focus)
                .on_click(cx.listener(|view, _, window, cx| view.open_local_rule(None, None, window, cx))))))
    }
}

fn issue(index: usize, message: &'static str, field: &str) -> Error
{
    let path = format!("{FIELD_PREFIX}[{index}].{field}");
    Error::Diagnostic { code: "E_SCHEMA", message, details: json!({"field_path":path}) }
}

/// @brief 편집기와 이탈 확인 모두에서 미지정 수량과 실제 숫자 0을 구별한다.
fn initial_number(value: &Value) -> String
{
    if value.is_number()
    {
        value.to_string()
    }
    else
    {
        String::new()
    }
}

impl RuleDraft
{
    fn new(index: usize, previous: &Value, target: RuleTarget, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let widths = std::array::from_fn(|index| {
            let (axis, title) = AXES[index];
            let stored = &previous["max_cell_mm"][axis];
            let value = initial_number(stored);
            cx.new(|cx| Note::new(format!("solver-local-width-{axis}"), format!("{title} 목표 폭 (mm)"), cx)
                .with_tab_index(75 + index as isize).with_value(value))
        });
        let old_priority = previous["priority"].as_u64().unwrap_or(0);
        let priority = cx.new(|cx| Note::new("solver-local-priority", "우선순위", cx).with_tab_index(78).with_value(old_priority.to_string()));
        let quantity_focus = std::array::from_fn(|index|
        {
            let input = widths.get(index).unwrap_or(&priority);
            FocusTarget::for_input(input.read(cx).focus.clone(), window, cx)
        });
        Self { index, target, widths, priority, quantity_focus }
    }

    fn value(&self, previous: &Value, cx: &Context<Workspace>) -> Result<Value>
    {
        let error = |message: &'static str, field: &str| issue(self.index, message, field);
        let mut fields = match &self.target
        {
            RuleTarget::Object(target) => target.fields(self.index)?,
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

    fn render(&self, cx: &mut Context<Workspace>) -> Div
    {
        let target = match &self.target
        {
            RuleTarget::Gap(gap) => gap.render(),
            RuleTarget::Object(object) => object.render(cx),
        };
        div().flex().flex_col().gap_2().child(target)
            .child(div().flex().flex_wrap().gap_2().children(self.widths.iter().chain(std::iter::once(&self.priority))
                .zip(&self.quantity_focus).map(|(input, focus)| focus.track_input(input.clone()).min_w(px(155.)).flex_1())))
            .child(div().flex().child(control("solver-local-mesh-cancel", "국부 격자 편집 취소", 79)
                .on_click(cx.listener(|view, _, window, cx| view.cancel_local_rule(window, cx)))))
    }
}

impl Workspace
{
    fn open_local_rule(&mut self, index: Option<usize>, kind: Option<ObjectKind>, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if let Some(grid) = view.grid_draft.as_mut().filter(|grid| !grid.composing(cx))
            {
                let local = &mut grid.local;
                let slot = index.unwrap_or(local.saved.len());
                let previous = local.saved.get(slot).unwrap_or(&Value::Null);
                let target = if let Some(kind) = kind
                {
                    RuleTarget::Object(ObjectDraft::new(kind, &local.targets, previous, cx))
                }
                else
                {
                    RuleTarget::Gap(GapTarget::new(previous, window, cx))
                };
                let edit = RuleDraft::new(slot, previous, target, window, cx);
                let focus = match &edit.target
                {
                    RuleTarget::Gap(gap) => Some(gap.name_focus(cx)),
                    RuleTarget::Object(object) if object.has_selection() => Some(edit.widths[0].read(cx).focus.clone()),
                    RuleTarget::Object(object) => object.choice_focus(),
                };
                local.edit = Some(edit);
                local.anchor.scroll_to(window, cx);
                if let Some(focus) = focus
                {
                    focus.focus(window, cx);
                }
                super::RejectedInput::clear_group(&mut view.error, &mut grid.rejected);
                cx.notify();
            }
        }
    }

    pub(super) fn cancel_local_rule(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if let Some(grid) = view.grid_draft.as_mut().filter(|grid| !grid.composing(cx))
            {
                if let Some(edit) = grid.local.edit.take()
                {
                    let add = match edit.target
                    {
                        RuleTarget::Gap(_) => &grid.local.add_gap_focus,
                        RuleTarget::Object(object) =>
                        {
                            let index = ObjectKind::ALL.iter().position(|kind| *kind == object.kind).unwrap_or_default();
                            &grid.local.add_object_focus[index]
                        }
                    };
                    grid.local.edit_focus.get(edit.index).unwrap_or(add).focus(window, cx);
                }
                super::RejectedInput::clear_group(&mut view.error, &mut grid.rejected);
                cx.notify();
            }
        }
    }

}

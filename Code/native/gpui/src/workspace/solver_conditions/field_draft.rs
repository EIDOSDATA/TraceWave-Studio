//! @brief 필드 기록의 주파수와 영역을 새 저장 조건으로 편집한다.

use super::{AXES, Workspace, control, label, rows, section_title, text, uuid};
use crate::{note::Note, workspace::scroll_focus};
use gpui::{Context, Div, Entity, FocusHandle, KeyDownEvent, Role, ScrollAnchor, ScrollHandle, Subscription, Window,
    div, prelude::*, px, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, MoveReceipt, Project, Result};
use uuid::Uuid;

const FIELDS: [(&str, &str, &str); 8] = [
    ("solver-field-name", "새 조건 이름", "condition.name"),
    ("solver-field-hz", "기록 주파수 (Hz)", "settings.field_probe.frequency_hz"),
    ("solver-field-x-start", "X 시작 또는 단면 좌표 (mm)", "settings.field_probe.x_mm[0]"),
    ("solver-field-x-stop", "X 끝 (mm)", "settings.field_probe.x_mm[1]"),
    ("solver-field-y-start", "Y 시작 또는 단면 좌표 (mm)", "settings.field_probe.y_mm[0]"),
    ("solver-field-y-stop", "Y 끝 (mm)", "settings.field_probe.y_mm[1]"),
    ("solver-field-z-start", "Z 시작 또는 단면 좌표 (mm)", "settings.field_probe.z_mm[0]"),
    ("solver-field-z-stop", "Z 끝 (mm)", "settings.field_probe.z_mm[1]"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Region
{
    Unset,
    Plane(usize),
    Volume,
}

const REGIONS: [(Region, &str, &str); 5] = [
    (Region::Unset, "solver-field-record-none", "기록 안 함"),
    (Region::Plane(0), "solver-field-plane-x", "X 단면"),
    (Region::Plane(1), "solver-field-plane-y", "Y 단면"),
    (Region::Plane(2), "solver-field-plane-z", "Z 단면"),
    (Region::Volume, "solver-field-volume", "체적"),
];
const MAGNETIC: [(Option<bool>, &str, &str); 3] = [
    (None, "solver-field-h-unset", "미정"),
    (Some(false), "solver-field-h-off", "기록 안 함"),
    (Some(true), "solver-field-h-on", "기록"),
];

pub(super) struct FieldDraft
{
    revision: Uuid,
    source: Uuid,
    source_name: String,
    command: Uuid,
    region: Region,
    magnetic: Option<bool>,
    inputs: [Entity<Note>; FIELDS.len()],
    input_anchors: [ScrollAnchor; FIELDS.len()],
    area_focus: [FocusHandle; REGIONS.len()],
    area_anchor: ScrollAnchor,
    magnetic_focus: [FocusHandle; MAGNETIC.len()],
    magnetic_anchor: ScrollAnchor,
    action_focus: [FocusHandle; 2],
    action_anchor: ScrollAnchor,
    _scroll: Vec<Subscription>,
}

impl FieldDraft
{
    /// @brief 저장된 평면 또는 체적과 선택적 자기장 설정으로 초안을 연다.
    fn new(condition: &Value, revision: Uuid, scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Result<Self>
    {
        let source = uuid(&condition["id"]).ok_or(Error::Integrity("필드 편집의 기준 조건 ID가 없습니다."))?;
        let probe = &condition["settings"]["field_probe"];
        let axes = AXES.map(|(key, _)| &probe[format!("{key}_mm")]);
        let region = if probe.is_object()
        {
            axes.iter().position(|value| value.is_number()).map_or(Region::Volume, Region::Plane)
        }
        else
        {
            Region::Unset
        };
        let inputs = std::array::from_fn(|index| {
            let (id, title, _) = FIELDS[index];
            let initial = match index
            {
                0 => &Value::Null,
                1 => &probe["frequency_hz"],
                _ =>
                {
                    let value = axes[(index - 2) / 2];
                    match ((index - 2) % 2, value.is_number())
                    {
                        (0, true) => value,
                        (endpoint, _) => &value[endpoint],
                    }
                }
            };
            let value = if initial.is_number() { initial.to_string() } else { String::new() };
            let tab = if index == 0 { 34 } else { 39 + index as isize };
            cx.new(|cx| Note::new(id, title, cx).with_tab_index(tab).with_value(value))
        });
        let input_anchors = std::array::from_fn(|_| ScrollAnchor::for_handle(scroll.clone()));
        let area_anchor = ScrollAnchor::for_handle(scroll.clone());
        let magnetic_anchor = ScrollAnchor::for_handle(scroll.clone());
        let action_anchor = ScrollAnchor::for_handle(scroll.clone());
        let mut subscriptions: Vec<_> = inputs.iter().zip(&input_anchors).map(|(input, anchor)| {
            let handle = input.read(cx).focus.clone();
            scroll_focus(&handle, anchor, window, cx)
        }).collect();
        let mut focus = |tab, anchor: &ScrollAnchor| {
            let handle = cx.focus_handle().tab_index(tab).tab_stop(true);
            subscriptions.push(scroll_focus(&handle, anchor, window, cx));
            handle
        };
        let area_focus = std::array::from_fn(|index| focus(35 + index as isize, &area_anchor));
        let magnetic_focus = std::array::from_fn(|index| focus(47 + index as isize, &magnetic_anchor));
        let action_focus = std::array::from_fn(|index| focus(50 + index as isize, &action_anchor));
        Ok(Self { revision, source, source_name: text(&condition["name"]).to_owned(), command: Uuid::new_v4(),
            region, magnetic: probe["magnetic"].as_bool(), inputs, input_anchors, area_focus, area_anchor,
            magnetic_focus, magnetic_anchor, action_focus, action_anchor, _scroll: subscriptions })
    }

    /// @brief 평면의 법선축에는 좌표 하나, 다른 축에는 구간의 양끝을 표시한다.
    pub(super) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        div().flex().flex_col().gap_2()
            .child(section_title("새 필드 기록 조건 편집"))
            .child(label("solver-field-source", format!("기준 조건 {}", self.source_name)))
            .child(self.input(0))
            .child(div().id("solver-field-region").anchor_scroll(Some(self.area_anchor.clone())).flex().flex_col().gap_1()
                .role(Role::Group).aria_label("필드 기록 영역")
                .child(section_title("기록 영역"))
                .child(div().flex().flex_wrap().gap_2().children(REGIONS.into_iter().enumerate().map(|(index, (region, id, title))| {
                    let selected = self.region == region;
                    control(id, title, 35 + index as isize).track_focus(&self.area_focus[index]).role(Role::RadioButton)
                        .aria_selected(selected).when(selected, |button| button.bg(rgb(0xdceaf8)))
                        .on_click(cx.listener(move |view, _, _, cx| view.set_field_region(region, cx)))
                }))))
            .when(self.region != Region::Unset, |pane| {
                pane.child(self.input(1))
                    .children(AXES.into_iter().enumerate().map(|(index, (_, title))| {
                        let start = 2 + 2 * index;
                        div().id(("solver-field-axis-fields", index)).flex().flex_wrap().gap_2().role(Role::Group).aria_label(format!("{title}축"))
                            .child(self.input(start))
                            .when(self.region != Region::Plane(index), |row| row.child(self.input(start + 1)))
                    }))
                    .child(div().id("solver-field-h-options").anchor_scroll(Some(self.magnetic_anchor.clone())).flex().flex_col().gap_1()
                        .role(Role::Group).aria_label("자기장 H")
                        .child(section_title("자기장 H"))
                        .child(div().flex().flex_wrap().gap_2().children(MAGNETIC.into_iter().enumerate().map(|(index, (magnetic, id, title))| {
                            let selected = self.magnetic == magnetic;
                            control(id, title, 47 + index as isize).track_focus(&self.magnetic_focus[index]).role(Role::RadioButton)
                                .aria_selected(selected).when(selected, |button| button.bg(rgb(0xdceaf8)))
                                .on_click(cx.listener(move |view, _, _, cx| view.set_field_magnetic(magnetic, cx)))
                        }))))
            })
            .when_some(error, |pane, error| pane.child(div().id("solver-field-error").accessibility_id("solver-field-error")
                .role(Role::Alert).aria_label(error.to_owned()).child(error.to_owned())))
            .child(div().id("solver-field-actions").anchor_scroll(Some(self.action_anchor.clone())).flex().flex_wrap().gap_2()
                .child(control("solver-field-apply", "새 필드 조건 적용", 50).track_focus(&self.action_focus[0])
                    .on_click(cx.listener(|view, _, window, cx| view.apply_field_draft(window, cx))))
                .child(control("solver-field-cancel", "취소", 51).track_focus(&self.action_focus[1])
                    .on_click(cx.listener(|view, _, window, cx| view.cancel_field_draft(window, cx)))))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && view.conditions.as_ref().and_then(|view| view.field_draft.as_ref())
                    .is_some_and(|draft| !draft.composing(cx))
                {
                    view.cancel_field_draft(window, cx);
                    cx.stop_propagation();
                }
            }))
    }

    fn input(&self, index: usize) -> gpui::Stateful<Div>
    {
        div().id(("solver-field-input-group", index)).anchor_scroll(Some(self.input_anchors[index].clone()))
            .flex_1().min_w(px(210.)).child(self.inputs[index].clone())
    }

    fn composing(&self, cx: &Context<Workspace>) -> bool
    {
        self.inputs.iter().any(|input| input.read(cx).committed_value().is_none())
    }

    /// @brief 같은 원문 숫자 표현을 보존하고 입력한 새 값만 유한한 수로 만든다.
    fn number(&self, index: usize, cx: &Context<Workspace>) -> Result<Value>
    {
        let binding = self.inputs[index].read(cx);
        let input = binding.value().trim();
        if let Ok(value) = serde_json::from_str::<Value>(input)
        {
            if value.is_number()
            {
                return Ok(value);
            }
        }
        input.parse::<f64>().ok().and_then(serde_json::Number::from_f64).map(Value::Number)
            .ok_or_else(|| Error::FieldContext {
                cause: Box::new(Error::Unit("유한한 수를 입력하십시오.")), path: FIELDS[index].2,
            })
    }

    fn probe(&self, cx: &Context<Workspace>) -> Result<Option<Value>>
    {
        if self.region == Region::Unset
        {
            return Ok(None);
        }
        let mut probe = json!({"frequency_hz": self.number(1, cx)?});
        for (axis, (key, _)) in AXES.into_iter().enumerate()
        {
            let index = 2 + 2 * axis;
            let start = self.number(index, cx)?;
            let value = if self.region == Region::Plane(axis)
            {
                start
            }
            else
            {
                let stop = self.number(index + 1, cx)?;
                if stop.as_f64() <= start.as_f64()
                {
                    return Err(Error::FieldContext {
                        cause: Box::new(Error::Schema("끝 좌표는 시작 좌표보다 커야 합니다.")), path: FIELDS[index + 1].2,
                    });
                }
                json!([start, stop])
            };
            probe[format!("{key}_mm")] = value;
        }
        if let Some(magnetic) = self.magnetic
        {
            probe["magnetic"] = json!(magnetic);
        }
        Ok(Some(probe))
    }

    fn apply(&self, project: &mut Project, cx: &Context<Workspace>) -> Result<MoveReceipt>
    {
        if self.composing(cx)
        {
            return Err(Error::Conflict("입력 중인 문자 조합을 완료하십시오."));
        }
        let probe = self.probe(cx)?;
        project.apply_desktop_solver_field(self.revision, self.source, self.command, self.inputs[0].read(cx).value(), probe.as_ref())
    }

    fn focus_error(&self, error: &Error, window: &mut Window, cx: &mut Context<Workspace>) -> String
    {
        if let Error::FieldContext { path, .. } = error
        {
            let index = FIELDS.iter().position(|(_, _, field)| field == path)
                .or_else(|| (*path == "settings.field_probe").then_some(1));
            if let Some(index) = index
            {
                self.inputs[index].read(cx).focus.clone().focus(window, cx);
            }
            return format!("{error} · {path}");
        }
        error.to_string()
    }
}

impl Workspace
{
    pub(super) fn open_field_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some(revision) = view.revision().filter(|revision| *revision == self.project.head()) else
        {
            return;
        };
        let Some(condition) = rows(&view.report["saved"]).iter().find(|condition| uuid(&condition["id"]) == view.selected) else
        {
            return;
        };
        match FieldDraft::new(condition, revision, &self.scroll, window, cx)
        {
            Ok(draft) =>
            {
                self.scroll.set_offset(Default::default());
                draft.inputs[0].read(cx).focus.clone().focus(window, cx);
                view.field_draft = Some(draft);
                view.error = None;
            }
            Err(error) => view.error = Some(error.to_string()),
        }
        cx.notify();
    }

    fn set_field_region(&mut self, region: Region, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if let Some(draft) = &mut view.field_draft
            {
                draft.region = region;
                view.error = None;
                cx.notify();
            }
        }
    }

    fn set_field_magnetic(&mut self, magnetic: Option<bool>, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if let Some(draft) = &mut view.field_draft
            {
                draft.magnetic = magnetic;
                cx.notify();
            }
        }
    }

    fn apply_field_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some(draft) = &view.field_draft else
        {
            return;
        };
        self.scroll.set_offset(Default::default());
        match draft.apply(&mut self.project, cx)
        {
            Ok(receipt) =>
            {
                view.pending = Some((draft.command, receipt.new_revision));
                view.field_draft = None;
                view.error = None;
                if let Some(focus) = &self.save_revision_focus
                {
                    focus.focus(window, cx);
                }
            }
            Err(error) => view.error = Some(draft.focus_error(&error, window, cx)),
        }
        cx.notify();
    }

    fn cancel_field_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            view.field_draft = None;
            view.error = None;
            view.field_focus.focus(window, cx);
            cx.notify();
        }
    }
}

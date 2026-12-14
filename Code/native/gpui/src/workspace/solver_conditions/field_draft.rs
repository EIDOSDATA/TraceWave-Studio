//! @brief 필드 기록의 주파수와 영역을 새 저장 조건으로 편집한다.

use super::{AXES, Workspace, control, label, rows, section_title, termination::output_number, text, uuid};
use super::departure::AppliedInput;
use crate::note::Note;
use crate::workspace::{FocusTarget, TargetDeparture, input_review::Comparison};
use gpui::{Context, Div, Entity, FocusHandle, KeyDownEvent, Role, Window,
    div, prelude::*, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, MoveReceipt, Project, Result};
use uuid::Uuid;

mod departure;
mod feedback;

const FIELDS: [(&str, &str, &str); 8] = [
    ("solver-field-name", "새 조건 이름", "condition.name"),
    ("solver-field-hz", "기록 주파수 (Hz)", "settings.field_probe.frequency_hz"),
    ("solver-field-x-start", "X 시작 (mm)", "settings.field_probe.x_mm[0]"),
    ("solver-field-x-stop", "X 끝 (mm)", "settings.field_probe.x_mm[1]"),
    ("solver-field-y-start", "Y 시작 (mm)", "settings.field_probe.y_mm[0]"),
    ("solver-field-y-stop", "Y 끝 (mm)", "settings.field_probe.y_mm[1]"),
    ("solver-field-z-start", "Z 시작 (mm)", "settings.field_probe.z_mm[0]"),
    ("solver-field-z-stop", "Z 끝 (mm)", "settings.field_probe.z_mm[1]"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Region
{
    Unset,
    Plane(usize),
    Volume,
}

impl Region
{
    /// @brief 현재 단면의 법선축에만 좌표 한 값을 요구하고 나머지 축은 시작과 끝을 구별한다.
    fn title(self, index: usize) -> &'static str
    {
        match (self, index)
        {
            (Self::Plane(0), 2) => "X 단면 좌표 (mm)",
            (Self::Plane(1), 4) => "Y 단면 좌표 (mm)",
            (Self::Plane(2), 6) => "Z 단면 좌표 (mm)",
            _ => FIELDS[index].1,
        }
    }
}

/// @brief 선택 상태를 배경색 외에도 채운 원으로 구별하고 접근성 이름에는 기호를 붙이지 않는다.
fn choice(id: &'static str, title: &'static str, order: isize, selected: bool) -> gpui::Stateful<Div>
{
    let marker = if selected { "●" } else { "○" };
    crate::workspace::named_control_frame(id, title, order).role(Role::RadioButton)
        .aria_selected(selected).when(selected, |button| button.bg(rgb(0xdceaf8)))
        .child(format!("{marker} {title}"))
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
    initial: [String; FIELDS.len()],
    initial_region: Region,
    initial_magnetic: Option<bool>,
    rejected: Option<(Vec<Comparison>, FocusHandle)>,
    input_focus: [FocusTarget; FIELDS.len()],
    area_focus: [FocusTarget; REGIONS.len()],
    magnetic_focus: [FocusTarget; MAGNETIC.len()],
    action_focus: [FocusTarget; 2],
}

impl FieldDraft
{
    /// @brief 저장된 평면 또는 체적과 선택적 자기장 설정으로 초안을 연다.
    fn new(condition: &Value, revision: Uuid, window: &mut Window,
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
            let id = FIELDS[index].0;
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
            cx.new(|cx| Note::new(id, region.title(index), cx).with_tab_index(tab).with_value(value))
        });
        let magnetic = probe["magnetic"].as_bool();
        let initial = inputs.each_ref().map(|input| input.read(cx).value().to_owned());
        let input_focus = inputs.each_ref().map(|input| FocusTarget::for_input(input.read(cx).focus.clone(), window, cx));
        let area_focus = std::array::from_fn(|index| FocusTarget::new(35 + index as isize, window, cx));
        let magnetic_focus = std::array::from_fn(|index| FocusTarget::new(47 + index as isize, window, cx));
        let action_focus = std::array::from_fn(|index| FocusTarget::new(50 + index as isize, window, cx));
        Ok(Self
        {
            revision, source, source_name: text(&condition["name"]).to_owned(), command: Uuid::new_v4(),
            region, magnetic, inputs, initial, initial_region: region, initial_magnetic: magnetic, rejected: None,
            input_focus, area_focus, magnetic_focus, action_focus,
        })
    }

    /// @brief 평면의 법선축에는 좌표 하나, 다른 축에는 구간의 양끝을 표시한다.
    pub(super) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        let error = error.filter(|_|
        {
            self.rejected.as_ref().is_none_or(|(rows, _)|
            {
                self.review_input(cx).is_some_and(|input| input.comparisons == *rows)
            })
        });
        div().flex().flex_col().gap_2()
            .child(section_title("새 필드 기록 조건 편집"))
            .child(label("solver-field-source", format!("기준 조건 {}", self.source_name)))
            .child(self.input(0, error))
            .child(div().id("solver-field-region").flex().flex_col().gap_1()
                .role(Role::Group).aria_label("필드 기록 영역")
                .child(section_title("기록 영역"))
                .child(div().flex().flex_wrap().gap_2().children(REGIONS.into_iter().enumerate().map(|(index, (region, id, title))| {
                    let selected = self.region == region;
                    self.area_focus[index].track(choice(id, title, 35 + index as isize, selected)
                        .on_click(cx.listener(move |view, _, _, cx| view.set_field_region(region, cx))))
                }))))
            .when(self.region != Region::Unset, |pane| {
                pane.child(self.input(1, error))
                    .children(AXES.into_iter().enumerate().map(|(index, (_, title))| {
                        let start = 2 + 2 * index;
                        div().id(("solver-field-axis-fields", index)).flex().flex_wrap().gap_2().role(Role::Group).aria_label(format!("{title}축"))
                            .child(self.input(start, error))
                            .when(self.region != Region::Plane(index), |row| row.child(self.input(start + 1, error)))
                    }))
                    .child(div().id("solver-field-h-options").flex().flex_col().gap_1()
                        .role(Role::Group).aria_label("자기장 H")
                        .child(section_title("자기장 H"))
                        .child(div().flex().flex_wrap().gap_2().children(MAGNETIC.into_iter().enumerate().map(|(index, (magnetic, id, title))| {
                            let selected = self.magnetic == magnetic;
                            self.magnetic_focus[index].track(choice(id, title, 47 + index as isize, selected)
                                .on_click(cx.listener(move |view, _, _, cx| view.set_field_magnetic(magnetic, cx))))
                        }))))
            })
            .children(feedback::other(error, self.region))
            .child(div().id("solver-field-actions").flex().flex_wrap().gap_2()
                .child(self.action_focus[0].track(control("solver-field-apply", "새 필드 조건 적용", 50)
                    .on_click(cx.listener(|view, _, window, cx| view.apply_field_draft(window, cx)))))
                .child(self.action_focus[1].track(control("solver-field-cancel", "취소", 51)
                    .on_click(cx.listener(|view, _, window, cx| view.cancel_field_draft(window, cx))))))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && view.conditions.as_ref().and_then(|view| view.field_draft.as_ref())
                    .is_some_and(|draft| !draft.composing(cx))
                {
                    view.cancel_field_draft(window, cx);
                    cx.stop_propagation();
                }
            }))
    }

    /// @brief 문자 조합이 끝나기 전에 기록 영역이나 편집기를 바꾸지 않는다.
    fn composing(&self, cx: &Context<Workspace>) -> bool
    {
        self.inputs.iter().any(|input| input.read(cx).committed_value().is_none())
    }

    /// @brief 같은 원문 숫자 표현을 보존하고 입력한 새 값만 유한한 수로 만든다.
    fn number(&self, index: usize, cx: &Context<Workspace>) -> Result<Value>
    {
        let value = output_number(self.inputs[index].read(cx).value(), FIELDS[index].2)?;
        if index >= 2 && value.as_f64().is_none_or(|mm| mm.abs() > 1e6)
        {
            return Err(Error::FieldContext
            {
                cause: Box::new(Error::Schema("좌표를 -1000000 mm 이상 1000000 mm 이하로 입력하십시오.")),
                path: FIELDS[index].2,
            });
        }
        Ok(value)
    }

    /// @brief 현재 화면에 사용한 좌표만 필드 설정에 포함한다.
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

    /// @brief 기존 조건과 별개의 필드 조건을 한 번만 적용한다.
    fn apply(&self, project: &mut Project, cx: &Context<Workspace>) -> Result<MoveReceipt>
    {
        if self.composing(cx)
        {
            return Err(Error::Conflict("입력 중인 문자 조합을 완료하십시오."));
        }
        let probe = self.probe(cx)?;
        project.apply_desktop_solver_field(self.revision, self.source, self.command, self.inputs[0].read(cx).value(), probe.as_ref())
    }

    /// @brief 원문 진단을 유지하면서 고칠 입력으로 이동한다.
    fn focus_error(&self, error: &Error, window: &mut Window, cx: &mut Context<Workspace>) -> String
    {
        if let Error::FieldContext { path, .. } = error
        {
            if let Some(index) = feedback::index(path)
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
    /// @brief 현재 저장 개정에 있는 기준 조건에서 초안을 만든다.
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
        match FieldDraft::new(condition, revision, window, cx)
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

    /// @brief 좌표와 입력 이력을 유지하며 활성 입력의 이름만 바꾼다.
    fn set_field_region(&mut self, region: Region, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if let Some(draft) = &mut view.field_draft
            {
                if draft.composing(cx)
                {
                    return;
                }
                for index in [2, 4, 6]
                {
                    if draft.region.title(index) != region.title(index)
                    {
                        draft.inputs[index].update(cx, |input, cx| input.set_label(region.title(index), cx));
                    }
                }
                draft.region = region;
                draft.rejected = None;
                view.error = None;
                cx.notify();
            }
        }
    }

    /// @brief 자기장 기록 미정과 명시적인 기록 여부를 구분한다.
    fn set_field_magnetic(&mut self, magnetic: Option<bool>, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if let Some(draft) = &mut view.field_draft
            {
                if draft.composing(cx)
                {
                    return;
                }
                draft.magnetic = magnetic;
                cx.notify();
            }
        }
    }

    /// @brief 적용 전 비교값과 명령을 보존하여 저장 대기와 재시도를 구분한다.
    pub(super) fn apply_field_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some(draft) = &mut view.field_draft else
        {
            return;
        };
        let review = draft.review_input(cx);
        match draft.apply(&mut self.project, cx)
        {
            Ok(receipt) =>
            {
                self.scroll.set_offset(Default::default());
                view.applied_input = review.map(AppliedInput::new);
                view.pending = Some((draft.command, receipt.new_revision));
                view.field_draft = None;
                view.error = None;
                if let Some(focus) = &self.save_revision_focus
                {
                    focus.focus(window, cx);
                }
            }
            Err(error) =>
            {
                view.error = Some(draft.focus_error(&error, window, cx));
                let focus = window.focused(cx).filter(|focus| draft.inputs.iter().any(|input| &input.read(cx).focus == focus));
                draft.rejected = review.zip(focus).map(|(form, focus)| (form.comparisons, focus));
            }
        }
        cx.notify();
    }

    /// @brief 취소와 Esc도 작업 전환과 같은 이탈 확인을 거친다.
    fn cancel_field_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.request_target_departure(TargetDeparture::Dismiss, window, cx)
        {
            self.discard_field_draft(window, cx);
        }
    }

    /// @brief 바뀐 값이 없거나 명시적으로 버릴 때만 기준 조건으로 돌아간다.
    pub(in crate::workspace) fn discard_field_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if view.field_draft.as_ref().is_some_and(|draft| draft.composing(cx))
            {
                return;
            }
            view.field_draft = None;
            view.error = None;
            view.field_focus.focus(window, cx);
            cx.notify();
        }
    }
}

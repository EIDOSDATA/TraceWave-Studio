//! @brief 저장 조건의 계산 단계와 에너지 종료 비율을 읽고 새 조건으로 적용한다.

use super::{MeshPreview, Section, Workspace, condition_card, control, field_recording, independent_loss, label, output_review,
    radiation_recording, rows,
    section_title, shown, table_with_spans, text, uuid};
use crate::note::Note;
use gpui::{Context, Div, Entity, FocusHandle, KeyDownEvent, Role, Window, div, prelude::*, px};
use serde_json::Value;
use tracewave_core::{Error, MoveReceipt, Project, Result};
use uuid::Uuid;

const FIELDS: [(&str, &str, &str, &str); 3] = [
    ("solver-stop-name", "새 조건 이름", "name", "condition.name"),
    ("solver-stop-steps", "최대 계산 단계", "max_timesteps", "settings.max_timesteps"),
    ("solver-stop-energy", "종료 에너지 비율", "end_criterion", "settings.end_criterion"),
];

#[derive(Clone, Copy)]
pub(super) struct OutputEdit<'a>
{
    pub termination: &'a FocusHandle,
    pub field: &'a FocusHandle,
    pub radiation: &'a FocusHandle,
    pub loss: &'a FocusHandle,
}

pub(super) fn condition_output(condition: &Value, preview: Option<&MeshPreview>, review_focus: &output_review::ReviewFocus,
    edit: Option<OutputEdit<'_>>, cx: &mut Context<Workspace>) -> Div
{
    let settings = &condition["settings"];
    let data = FIELDS[1..].iter().map(|(id, title, key, _)| {
        ((*id).to_owned(), vec![(*title).to_owned(), shown(&settings[key], "")])
    }).collect();
    let field = settings["field_probe"].is_object();
    let radiation = settings["radiation"].is_object();
    let preview_id = match (settings["power_balance"].is_object(), field, radiation)
    {
        (true, _, _) => "solver-loss-preview-open",
        (false, true, true) => "solver-output-preview-open",
        (false, true, false) => "solver-field-preview-open",
        (false, false, true) => "solver-radiation-preview-open",
        (false, false, false) => "solver-output-budget-open",
    };
    let termination = div().flex().flex_col().gap_2().min_w(px(245.)).flex_1()
        .when_some(edit, |pane, edit| pane.child(div().flex()
            .child(control("solver-stop-edit", "새 종료 조건 편집", 43).track_focus(edit.termination)
                .on_click(cx.listener(|view, _, window, cx| view.open_termination_draft(window, cx))))))
        .child(table_with_spans("solver-stop-values", "저장 종료 조건", &["종료 항목", "저장 값"], &[2, 1], data));
    condition_card(condition).child(div().flex().flex_wrap().gap_3()
        .child(termination).child(div().min_w(px(245.)).flex_1().child(output_review::overview(settings))))
        .child(field_recording::saved(&settings["field_probe"], edit.map(|edit| edit.field), cx))
        .child(radiation_recording::saved(&settings["radiation"], edit.map(|edit| edit.radiation), cx))
        .child(independent_loss::saved(settings, edit.map(|edit| edit.loss), cx))
        .child(review_focus.button(preview_id, cx))
        .when_some(preview, |card, preview| card.child(review_focus.result(preview.render(Section::Output, cx))))
}

/// @brief 입력하지 않은 자릿수를 다시 만들지 않고 JSON의 수 표현을 읽는다.
pub(super) fn output_number(input: &str, path: &'static str) -> Result<Value>
{
    let input = input.trim();
    serde_json::from_str::<serde_json::Number>(input).ok()
        .or_else(|| input.parse::<f64>().ok().and_then(serde_json::Number::from_f64))
        .map(Value::Number).ok_or_else(|| Error::FieldContext {
            cause: Box::new(Error::Unit("유한한 수를 입력하십시오.")), path,
        })
}

pub(super) struct TerminationDraft
{
    revision: Uuid,
    source: Uuid,
    source_name: String,
    command: Uuid,
    inputs: [Entity<Note>; FIELDS.len()],
}

impl TerminationDraft
{
    fn new(condition: &Value, revision: Uuid, cx: &mut Context<Workspace>) -> Result<Self>
    {
        let source = uuid(&condition["id"]).ok_or(Error::Integrity("종료 조건의 원래 ID가 없습니다."))?;
        let inputs = std::array::from_fn(|index| {
            let (id, title, key, _) = FIELDS[index];
            let original = &condition["settings"][key];
            let value = if original.is_number() { original.to_string() } else { String::new() };
            cx.new(|cx| Note::new(id, title, cx).with_tab_index(34 + index as isize).with_value(value))
        });
        Ok(Self { revision, source, source_name: text(&condition["name"]).to_owned(), command: Uuid::new_v4(), inputs })
    }

    pub(super) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        div().flex().flex_col().gap_2().child(section_title("새 종료 조건 편집"))
            .child(label("solver-stop-source", format!("기준 조건 {}", self.source_name)))
            .child(div().flex().flex_wrap().gap_2().children(self.inputs.iter().map(|input|
                div().flex_1().min_w(px(180.)).child(input.clone()))))
            .when_some(error, |pane, error| pane.child(div().id("solver-stop-error").accessibility_id("solver-stop-error")
                .role(Role::Alert).aria_label(error.to_owned()).child(error.to_owned())))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("solver-stop-apply", "새 종료 조건 적용", 37)
                    .on_click(cx.listener(|view, _, window, cx| view.apply_termination_draft(window, cx))))
                .child(control("solver-stop-cancel", "취소", 38)
                    .on_click(cx.listener(|view, _, window, cx| view.cancel_termination_draft(window, cx)))))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && view.conditions.as_ref().and_then(|view| view.termination_draft.as_ref())
                    .is_some_and(|draft| draft.inputs.iter().all(|input| input.read(cx).committed_value().is_some()))
                {
                    view.cancel_termination_draft(window, cx);
                    cx.stop_propagation();
                }
            }))
    }

    fn apply(&self, project: &mut Project, cx: &Context<Workspace>) -> Result<MoveReceipt>
    {
        let [Some(name), Some(steps), Some(energy)] = self.inputs.each_ref().map(|input| input.read(cx).committed_value()) else
        {
            return Err(Error::Conflict("입력 중인 문자 조합을 완료하십시오."));
        };
        let steps = steps.trim().parse::<u64>().map_err(|_| Error::FieldContext {
            cause: Box::new(Error::Unit("최대 계산 단계는 정수로 입력하십시오.")), path: FIELDS[1].3,
        })?;
        let energy = energy.trim().parse::<f64>().ok().filter(|value| value.is_finite()).ok_or_else(|| Error::FieldContext {
            cause: Box::new(Error::Unit("종료 에너지 비율은 유한한 수로 입력하십시오.")), path: FIELDS[2].3,
        })?;
        project.apply_desktop_solver_termination(self.revision, self.source, self.command, name, steps, energy)
    }

    fn focus_error(&self, error: &Error, window: &mut Window, cx: &mut Context<Workspace>) -> String
    {
        if let Error::FieldContext { path, .. } = error
        {
            if let Some(index) = FIELDS.iter().position(|(_, _, _, field)| field == path)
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
    fn open_termination_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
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
        match TerminationDraft::new(condition, revision, cx)
        {
            Ok(draft) =>
            {
                self.scroll.set_offset(Default::default());
                draft.inputs[0].read(cx).focus.clone().focus(window, cx);
                view.termination_draft = Some(draft);
                view.error = None;
            }
            Err(error) => view.error = Some(error.to_string()),
        }
        cx.notify();
    }

    fn apply_termination_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some(draft) = &view.termination_draft else
        {
            return;
        };
        self.scroll.set_offset(Default::default());
        match draft.apply(&mut self.project, cx)
        {
            Ok(receipt) =>
            {
                view.pending = Some((draft.command, receipt.new_revision));
                view.termination_draft = None;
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

    fn cancel_termination_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            view.termination_draft = None;
            view.error = None;
            view.termination_focus.focus(window, cx);
            cx.notify();
        }
    }
}

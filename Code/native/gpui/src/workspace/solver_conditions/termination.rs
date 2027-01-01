//! @brief 저장 조건의 계산 단계와 에너지 종료 비율을 읽고 새 조건으로 적용한다.

use super::{FocusTarget, Workspace, control, label, rows, section_title, text, uuid};
use super::departure::{AppliedInput, RejectedInput};
use super::draft_actions::DraftActions;
use crate::note::Note;
use crate::workspace::TargetDeparture;
use gpui::{Context, Div, Entity, FocusHandle, KeyDownEvent, Window, div, prelude::*};
use serde_json::Value;
use tracewave_core::{Error, MoveReceipt, Project, Result};
use uuid::Uuid;

mod departure;
mod feedback;
mod values;

pub(super) use feedback::guidance;

const FIELDS: [(&str, &str, &str, &str); 3] = [
    ("solver-stop-name", "새 조건 이름", "name", "condition.name"),
    ("solver-stop-steps", "최대 계산 단계", "max_timesteps", "settings.max_timesteps"),
    ("solver-stop-energy", "종료 에너지 비율", "end_criterion", "settings.end_criterion"),
];

#[derive(Clone, Copy)]
pub(super) struct OutputEdit<'a>
{
    pub termination: &'a FocusTarget,
    pub field: &'a FocusTarget,
    pub radiation: &'a FocusTarget,
    pub loss: &'a FocusTarget,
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
    actions: DraftActions,
    inputs: [Entity<Note>; FIELDS.len()],
    initial: [String; FIELDS.len()],
    rejected: Option<RejectedInput<FocusHandle>>,
    input_focus: [FocusTarget; FIELDS.len()],
    action_focus: [FocusTarget; 2],
}

impl TerminationDraft
{
    /// @brief 원래 수치는 입력란에 보존하고 이름은 새 조건에 대해 받는다.
    fn new(condition: &Value, revision: Uuid, window: &mut Window, cx: &mut Context<Workspace>) -> Result<Self>
    {
        let source = uuid(&condition["id"]).ok_or(Error::Integrity("종료 조건의 원래 ID가 없습니다."))?;
        let inputs = std::array::from_fn(|index|
        {
            let (id, title, key, _) = FIELDS[index];
            let original = &condition["settings"][key];
            let value = if original.is_number()
            {
                original.to_string()
            }
            else
            {
                String::new()
            };
            cx.new(|cx| Note::new(id, title, cx).with_tab_index(34 + index as isize).with_value(value))
        });
        let initial = inputs.each_ref().map(|input| input.read(cx).value().to_owned());
        let input_focus = inputs.each_ref().map(|input| FocusTarget::for_input(input.read(cx).focus.clone(), window, cx));
        let action_focus = std::array::from_fn(|index| FocusTarget::new(37 + index as isize, window, cx));
        Ok(Self
        {
            revision, source, source_name: text(&condition["name"]).to_owned(), command: Uuid::new_v4(), inputs,
            actions: DraftActions::new(source), initial, rejected: None, input_focus, action_focus,
        })
    }

    /// @brief 확인창에서 돌아온 뒤 입력과 초점을 보존하고 이전 적용과 취소만 만료한다.
    pub(super) fn prepare_actions(&mut self, window: &Window)
    {
        if !self.action_focus[0].handle().is_rendered(window)
        {
            self.actions.renew();
        }
    }

    /// @brief 입력 중인 한글 조합에 따라 취소와 적용을 보호한다.
    pub(super) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        let error = error.filter(|_|
        {
            self.rejected.as_ref().is_none_or(|issue|
            {
                self.review_input(cx).is_some_and(|input| issue.current(&input.comparisons).is_some())
            })
        });
        let current = |view: &super::ConditionsView| view.termination_draft.as_ref().map(|d| (d.actions, d.action_focus[0].handle()));
        let apply = control("solver-stop-apply", "새 종료 조건 적용", 37);
        let cancel = control("solver-stop-cancel", "취소", 38);
        div().flex().flex_col().gap_2().child(section_title("새 종료 조건 편집"))
            .child(label("solver-stop-source", format!("기준 조건 {}", self.source_name)))
            .child(label("solver-stop-entry", "적용하면 새 조건이 생깁니다. 저장 후 별도로 실행하십시오.".to_owned()))
            .child(self.input(0, error))
            .child(label("solver-stop-limits", "계산 단계 1000~200000 · 에너지 비율 1e-9~1e-3".to_owned()))
            .child(div().flex().flex_wrap().gap_2().child(self.input(1, error)).child(self.input(2, error)))
            .children(feedback::other(error))
            .child(div().id(self.actions.id("solver-stop-actions")).flex().flex_wrap().gap_2()
                .child(self.action_focus[0].track(self.actions.bind(apply, current, Workspace::apply_termination_draft, cx)))
                .child(self.action_focus[1].track(self.actions.bind(cancel, current, Workspace::cancel_termination_draft, cx))))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx|
            {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() && !event.is_held
                    && !view.has_input_review() && view.conditions.as_ref().and_then(|view| view.termination_draft.as_ref())
                    .is_some_and(|draft| draft.inputs.iter().all(|input| input.read(cx).committed_value().is_some()))
                {
                    view.cancel_termination_draft(window, cx);
                    cx.stop_propagation();
                }
            }))
    }

    /// @brief 원래 저장 조건을 보존하고 확정한 입력으로 새 조건을 만든다.
    fn apply(&self, project: &mut Project, cx: &Context<Workspace>) -> Result<MoveReceipt>
    {
        let [Some(name), Some(steps), Some(energy)] = self.inputs.each_ref().map(|input| input.read(cx).committed_value()) else
        {
            return Err(Error::Conflict("입력 중인 문자 조합을 완료하십시오."));
        };
        let (steps, energy) = values::limits(steps, energy)?;
        project.apply_desktop_solver_termination(self.revision, self.source, self.command, name, steps, energy)
    }

    /// @brief 오류가 난 입력을 찾아 초점과 원래 진단을 함께 보존한다.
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
    /// @brief 같은 개정의 선택 조건이 있을 때만 새 종료 조건을 연다.
    pub(super) fn open_termination_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if self.has_input_review() || self.conditions.as_ref().is_some_and(|view| view.editing_conditions())
        {
            return;
        }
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
        match TerminationDraft::new(condition, revision, window, cx)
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

    /// @brief 저장 전 개정에 비교값을 연결하고 거절되면 입력을 유지한다.
    pub(super) fn apply_termination_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some(draft) = &mut view.termination_draft else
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
                view.termination_draft = None;
                view.error = None;
                if let Some(focus) = &self.save_revision_focus
                {
                    focus.focus(window, cx);
                }
            }
            Err(error) =>
            {
                draft.actions.renew();
                view.error = Some(draft.focus_error(&error, window, cx));
                if let Some(index) = view.error.as_deref().and_then(feedback::field)
                {
                    draft.input_focus[index].reveal_after_layout(&self.scroll);
                }
                let focus = window.focused(cx).filter(|focus| draft.inputs.iter().any(|input| &input.read(cx).focus == focus));
                let field = view.error.as_deref().and_then(feedback::field).map(|index| FIELDS[index].1);
                draft.rejected = review.zip(focus).map(|(form, focus)| RejectedInput::new(form.comparisons, focus, field));
            }
        }
        cx.notify();
    }

    /// @brief 취소와 Esc에서도 미적용 입력을 확인한다.
    fn cancel_termination_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.request_target_departure(TargetDeparture::Dismiss, window, cx)
        {
            self.discard_termination_draft(window, cx);
        }
    }

    /// @brief 명시적으로 버리거나 변경한 값이 없을 때만 종료 편집을 닫는다.
    pub(in crate::workspace) fn discard_termination_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if let Some(draft) = &view.termination_draft
                && draft.inputs.iter().any(|input| input.read(cx).committed_value().is_none())
            {
                return;
            }
            view.termination_draft = None;
            view.error = None;
            view.termination_focus.focus(window, cx);
            cx.notify();
        }
    }
}

/// @brief 한도 안의 단계라도 비율 교정 전후의 접근성 단추는 공유하지 않는다.
#[test]
fn termination_correction_uses_new_controls_for_the_same_condition()
{
    let source = Uuid::from_u128(65);
    let mut active = DraftActions::new(source);
    let before = active.id("solver-stop-actions");
    assert!(matches!(values::limits("10000", "1e-2"),
        Err(Error::FieldContext { path: "settings.end_criterion", .. })));
    active.renew();
    let corrected = active.id("solver-stop-actions");
    assert_ne!(before, corrected);
    assert_eq!(values::limits("10000", "1e-5").unwrap(), (10_000, 1e-5));
    assert_ne!(corrected, DraftActions::new(source).id("solver-stop-actions"));
}

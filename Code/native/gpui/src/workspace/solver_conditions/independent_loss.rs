//! @brief 전체 전력 수지에 저장된 독립 손실 조건과 직접 포트 주파수를 표시한다.

use super::{Workspace, control, label, radiation_recording::frequencies, rows, section_title, shown, table_with_spans,
    termination::output_number, text, uuid};
use super::departure::AppliedInput;
use crate::note::Note;
use crate::workspace::{FocusTarget, TargetDeparture, input_review::Comparison};
use gpui::{Context, Div, Entity, FocusHandle, Window, div, prelude::*};
use serde_json::{Value, json};
use tracewave_core::{Error, MoveReceipt, Project, Result};
use uuid::Uuid;

mod departure;
mod feedback;
mod form;

const LOSS: &str = "settings.power_balance";
const RESIDUAL: &str = "settings.power_balance.max_relative_residual";

/// @brief 요청된 전력 수지의 기준값을 같은 조건의 방사 주파수와 함께 읽는다.
pub(super) fn saved(settings: &Value, edit: Option<&super::FocusTarget>, cx: &mut Context<Workspace>) -> Div
{
    let pane = div().flex().flex_col().gap_2().child(section_title("유전체·도체 독립 손실"))
        .when_some(edit, |pane, focus|
        {
            let button = control("solver-loss-edit", "새 독립 손실 조건 편집", 46)
                .on_click(cx.listener(|view, _, window, cx| view.open_loss_draft(window, cx)));
            pane.child(div().flex().child(button.track_focus(&focus.handle())))
        });
    let loss = &settings["power_balance"];
    if !loss.is_object()
    {
        return pane.child(label("solver-loss-unset", "저장된 독립 손실 기준이 없습니다.".to_owned()))
            .when_some(edit, |pane, focus| focus.track_input(pane));
    }
    let data = vec![
        ("solver-loss-residual".to_owned(), vec!["최대 상대 잔차".to_owned(), shown(&loss["max_relative_residual"], "")]),
        ("solver-loss-direct-hz".to_owned(), vec!["NF2FF 직접 포트 주파수".to_owned(), frequencies(&settings["radiation"]["frequency_hz"])]),
    ];
    pane.child(table_with_spans("solver-loss-saved", "저장 독립 손실 조건", &["기록 항목", "저장 값"], &[2, 3], data))
        .when_some(edit, |pane, focus| focus.track_input(pane))
}

const RECORDING: [(&str, &str, bool); 2] = [
    ("solver-loss-off", "기록 안 함", false),
    ("solver-loss-on", "기록", true),
];

pub(super) struct LossDraft
{
    revision: Uuid,
    source: Uuid,
    source_name: String,
    command: Uuid,
    enabled: bool,
    radiation_hz: Option<String>,
    name: Entity<Note>,
    residual: Entity<Note>,
    initial_enabled: bool,
    initial_residual: String,
    rejected: Option<(Vec<Comparison>, FocusHandle)>,
    name_focus: FocusTarget,
    residual_focus: FocusTarget,
    options: [FocusTarget; RECORDING.len()],
    actions: [FocusTarget; 2],
}

impl LossDraft
{
    /// @brief 기준 조건에 있는 잔차 표기와 방사 주파수를 새 초안의 비교 기준으로 남긴다.
    fn new(condition: &Value, revision: Uuid, window: &mut Window,
        cx: &mut Context<Workspace>) -> Result<Self>
    {
        let source = uuid(&condition["id"]).ok_or(Error::Integrity("독립 손실의 기준 조건 ID가 없습니다."))?;
        let settings = &condition["settings"];
        let loss = &settings["power_balance"];
        let enabled = loss.is_object();
        let initial = if enabled { loss["max_relative_residual"].to_string() } else { String::new() };
        let name = cx.new(|cx| Note::new("solver-loss-name", "새 조건 이름", cx).with_tab_index(34));
        let residual = cx.new(|cx| Note::new("solver-loss-max-residual", "최대 상대 잔차", cx).with_tab_index(37).with_value(initial.clone()));
        let name_focus = FocusTarget::for_input(name.read(cx).focus.clone(), window, cx);
        let residual_focus = FocusTarget::for_input(residual.read(cx).focus.clone(), window, cx);
        let options = std::array::from_fn(|index| FocusTarget::new(35 + index as isize, window, cx));
        let actions = std::array::from_fn(|index| FocusTarget::new(38 + index as isize, window, cx));
        let radiation_hz = settings.get("radiation").map(|radiation| frequencies(&radiation["frequency_hz"]));
        Ok(Self
        {
            revision, source, source_name: text(&condition["name"]).to_owned(), command: Uuid::new_v4(), enabled,
            radiation_hz, name, residual, options, actions, name_focus, residual_focus,
            initial_enabled: enabled, initial_residual: initial, rejected: None,
        })
    }

    /// @brief 기록을 끄거나 초안을 취소해도 조합 중인 입력을 버리지 않는다.
    fn composing(&self, cx: &Context<Workspace>) -> bool
    {
        self.name.read(cx).committed_value().is_none() || self.residual.read(cx).committed_value().is_none()
    }

    /// @brief 잔차 입력은 기록할 때만 해석하고 방사 표본 여부와 수치 범위는 코어에서 검증한다.
    fn apply(&self, project: &mut Project, cx: &Context<Workspace>) -> Result<MoveReceipt>
    {
        let [Some(name), Some(residual)] = [self.name.read(cx).committed_value(), self.residual.read(cx).committed_value()] else
        {
            return Err(Error::Conflict("입력 중인 문자 조합을 완료하십시오."));
        };
        let power = if self.enabled
        {
            Some(json!({"max_relative_residual":output_number(residual, RESIDUAL)?}))
        }
        else
        {
            None
        };
        project.apply_desktop_solver_power_balance(self.revision, self.source, self.command, name, power.as_ref())
    }
}

impl Workspace
{
    /// @brief 저장한 조건과 현재 선택 개정이 일치할 때만 편집을 시작한다.
    fn open_loss_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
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
        match LossDraft::new(condition, revision, window, cx)
        {
            Ok(draft) =>
            {
                self.scroll.set_offset(Default::default());
                draft.name.read(cx).focus.clone().focus(window, cx);
                view.loss_draft = Some(draft);
                view.error = None;
            }
            Err(error) => view.error = Some(error.to_string()),
        }
        cx.notify();
    }

    /// @brief 기록을 껐다가 켜도 잔차 원문과 편집 위치를 보존한다.
    fn set_loss_enabled(&mut self, enabled: bool, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if let Some(draft) = &mut view.loss_draft
            {
                if draft.composing(cx)
                {
                    return;
                }
                draft.enabled = enabled;
                draft.rejected = None;
                view.error = None;
                cx.notify();
            }
        }
    }

    /// @brief 적용할 때만 명령을 발행하고 저장 대기 개정과 초안의 이탈 처리를 분리한다.
    pub(super) fn apply_loss_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some(draft) = &mut view.loss_draft else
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
                view.loss_draft = None;
                view.error = None;
                if let Some(focus) = &self.save_revision_focus
                {
                    focus.focus(window, cx);
                }
            }
            Err(error) =>
            {
                let (message, focus) = draft.focus_error(&error, window, cx);
                view.error = Some(message);
                draft.rejected = review.zip(focus).map(|(form, focus)| (form.comparisons, focus));
            }
        }
        cx.notify();
    }

    /// @brief 취소 단추와 Esc도 변경 내용을 확인하고 기록을 비운다.
    fn cancel_loss_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.request_target_departure(TargetDeparture::Dismiss, window, cx)
        {
            self.discard_loss_draft(window, cx);
        }
    }

    /// @brief 바뀐 입력이 없거나 사용자가 버린 경우에만 원래 기준 조건에 초점을 돌린다.
    pub(in crate::workspace) fn discard_loss_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if view.loss_draft.as_ref().is_some_and(|draft| draft.composing(cx))
            {
                return;
            }
            view.loss_draft = None;
            view.error = None;
            view.loss_focus.focus_after_layout(&self.scroll, window, cx);
            cx.notify();
        }
    }
}

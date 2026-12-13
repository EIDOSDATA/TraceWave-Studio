//! @brief 전체 전력 수지에 저장된 독립 손실 조건과 직접 포트 주파수를 표시한다.

use super::{Workspace, control, label, radiation_recording::frequencies, rows, section_title, shown, table_with_spans,
    termination::output_number, text, uuid};
use crate::{note::Note, workspace::scroll_focus};
use gpui::{Context, Div, Entity, FocusHandle, KeyDownEvent, Role, ScrollAnchor, ScrollHandle, Subscription, Window,
    div, prelude::*, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, MoveReceipt, Project, Result};
use uuid::Uuid;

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
            pane.child(div().flex().child(focus.track(button)))
        });
    let loss = &settings["power_balance"];
    if !loss.is_object()
    {
        return pane.child(label("solver-loss-unset", "저장된 독립 손실 기준이 없습니다.".to_owned()));
    }
    let data = vec![
        ("solver-loss-residual".to_owned(), vec!["최대 상대 잔차".to_owned(), shown(&loss["max_relative_residual"], "")]),
        ("solver-loss-direct-hz".to_owned(), vec!["NF2FF 직접 포트 주파수".to_owned(), frequencies(&settings["radiation"]["frequency_hz"])]),
    ];
    pane.child(table_with_spans("solver-loss-saved", "저장 독립 손실 조건", &["기록 항목", "저장 값"], &[2, 3], data))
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
    options: [FocusHandle; RECORDING.len()],
    actions: [FocusHandle; 2],
    fields_anchor: ScrollAnchor,
    actions_anchor: ScrollAnchor,
    _scroll: Vec<Subscription>,
}

impl LossDraft
{
    fn new(condition: &Value, revision: Uuid, scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Result<Self>
    {
        let source = uuid(&condition["id"]).ok_or(Error::Integrity("독립 손실의 기준 조건 ID가 없습니다."))?;
        let settings = &condition["settings"];
        let loss = &settings["power_balance"];
        let enabled = loss.is_object();
        let initial = if enabled { loss["max_relative_residual"].to_string() } else { String::new() };
        let name = cx.new(|cx| Note::new("solver-loss-name", "새 조건 이름", cx).with_tab_index(34));
        let residual = cx.new(|cx| Note::new("solver-loss-max-residual", "최대 상대 잔차", cx).with_tab_index(37).with_value(initial));
        let fields_anchor = ScrollAnchor::for_handle(scroll.clone());
        let actions_anchor = ScrollAnchor::for_handle(scroll.clone());
        let name_focus = name.read(cx).focus.clone();
        let residual_focus = residual.read(cx).focus.clone();
        let mut subscriptions = vec![
            scroll_focus(&name_focus, &fields_anchor, window, cx),
            scroll_focus(&residual_focus, &fields_anchor, window, cx),
        ];
        let mut focus = |tab, anchor: &ScrollAnchor| {
            let handle = cx.focus_handle().tab_index(tab).tab_stop(true);
            subscriptions.push(scroll_focus(&handle, anchor, window, cx));
            handle
        };
        let options = std::array::from_fn(|index| focus(35 + index as isize, &fields_anchor));
        let actions = std::array::from_fn(|index| focus(38 + index as isize, &actions_anchor));
        let radiation_hz = settings.get("radiation").map(|radiation| frequencies(&radiation["frequency_hz"]));
        Ok(Self { revision, source, source_name: text(&condition["name"]).to_owned(), command: Uuid::new_v4(), enabled,
            radiation_hz, name, residual, options, actions, fields_anchor, actions_anchor, _scroll: subscriptions })
    }

    pub(super) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        div().flex().flex_col().gap_2()
            .child(div().id("solver-loss-form").anchor_scroll(Some(self.fields_anchor.clone())).flex().flex_col().gap_2()
                .child(section_title("새 독립 손실 조건 편집"))
                .child(label("solver-loss-source", format!("기준 조건 {}", self.source_name)))
                .child(self.name.clone())
                .child(div().id("solver-loss-options").flex().flex_wrap().gap_2().role(Role::Group).aria_label("독립 손실 기록 선택")
                    .children(RECORDING.into_iter().enumerate().map(|(index, (id, title, enabled))| {
                        let selected = self.enabled == enabled;
                        control(id, title, 35 + index as isize).track_focus(&self.options[index]).role(Role::RadioButton)
                            .aria_selected(selected).when(selected, |button| button.bg(rgb(0xdceaf8)))
                            .on_click(cx.listener(move |view, _, _, cx| view.set_loss_enabled(enabled, cx)))
                    })))
                .when(self.enabled, |pane| {
                    let radiation = self.radiation_hz.as_ref().map_or_else(
                        || "기준 조건에 NF2FF 방사 기록이 없습니다.".to_owned(),
                        |value| format!("저장한 NF2FF 주파수 {value}"));
                    pane.child(label("solver-loss-basis-nf2ff", radiation))
                        .child(self.residual.clone())
                }))
            .when_some(error, |pane, error| pane.child(div().id("solver-loss-edit-error").accessibility_id("solver-loss-edit-error")
                .role(Role::Alert).aria_label(error.to_owned()).child(error.to_owned())))
            .child(div().id("solver-loss-actions").anchor_scroll(Some(self.actions_anchor.clone())).flex().flex_wrap().gap_2()
                .child(control("solver-loss-apply", "새 독립 손실 조건 적용", 38).track_focus(&self.actions[0])
                    .on_click(cx.listener(|view, _, window, cx| view.apply_loss_draft(window, cx))))
                .child(control("solver-loss-cancel", "취소", 39).track_focus(&self.actions[1])
                    .on_click(cx.listener(|view, _, window, cx| view.cancel_loss_draft(window, cx)))))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && view.conditions.as_ref().and_then(|view| view.loss_draft.as_ref())
                    .is_some_and(|draft| !draft.composing(cx))
                {
                    view.cancel_loss_draft(window, cx);
                    cx.stop_propagation();
                }
            }))
    }

    /// @brief 기록을 끄거나 초안을 취소해도 조합 중인 입력을 버리지 않는다.
    fn composing(&self, cx: &Context<Workspace>) -> bool
    {
        self.name.read(cx).committed_value().is_none() || self.residual.read(cx).committed_value().is_none()
    }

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

    fn focus_error(&self, error: &Error, window: &mut Window, cx: &mut Context<Workspace>) -> String
    {
        if let Error::FieldContext { path, .. } = error
        {
            match *path
            {
                "condition.name" => self.name.read(cx).focus.clone().focus(window, cx),
                RESIDUAL => self.residual.read(cx).focus.clone().focus(window, cx),
                LOSS if self.enabled && self.radiation_hz.is_some() =>
                    self.residual.read(cx).focus.clone().focus(window, cx),
                LOSS | "settings.radiation.frequency_hz" => self.options[usize::from(self.enabled)].focus(window, cx),
                _ => (),
            }
            return format!("{error} · {path}");
        }
        error.to_string()
    }
}

impl Workspace
{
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
        match LossDraft::new(condition, revision, &self.scroll, window, cx)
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
                view.error = None;
                cx.notify();
            }
        }
    }

    fn apply_loss_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some(draft) = &view.loss_draft else
        {
            return;
        };
        self.scroll.set_offset(Default::default());
        match draft.apply(&mut self.project, cx)
        {
            Ok(receipt) =>
            {
                view.pending = Some((draft.command, receipt.new_revision));
                view.loss_draft = None;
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

    fn cancel_loss_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if view.loss_draft.as_ref().is_some_and(|draft| draft.composing(cx))
            {
                return;
            }
            view.loss_draft = None;
            view.error = None;
            view.loss_focus.focus(window, cx);
            cx.notify();
        }
    }
}

//! @brief NF2FF 기록 주파수와 폐곡면 설정을 새 이름의 조건으로 편집한다.

use super::{Workspace, control, label, rows, section_title, termination::output_number, text, uuid};
use crate::{note::Note, workspace::scroll_focus};
use gpui::{Context, Div, Entity, FocusHandle, KeyDownEvent, Role, ScrollAnchor, ScrollHandle, Subscription, Window,
    div, prelude::*, px, rgb};
use serde_json::{Value, json};
use tracewave_core::{Error, MoveReceipt, Project, Result};
use uuid::Uuid;

const FREQUENCY_PATH: &str = "settings.radiation.frequency_hz";
const FIELDS: [(&str, &str, &str); 7] = [
    ("solver-radiation-name", "새 조건 이름", "condition.name"),
    ("solver-radiation-hz-1", "주파수 1 (Hz)", FREQUENCY_PATH),
    ("solver-radiation-hz-2", "주파수 2 (Hz, 선택)", FREQUENCY_PATH),
    ("solver-radiation-hz-3", "주파수 3 (Hz, 선택)", FREQUENCY_PATH),
    ("solver-radiation-theta-step", "theta 간격 (°)", "settings.radiation.theta_step_deg"),
    ("solver-radiation-phi-step", "phi 간격 (°)", "settings.radiation.phi_step_deg"),
    ("solver-radiation-clearance-mm", "기판과 폐곡면 사이 거리 (mm, 비우면 자동)", "settings.radiation.box_clearance_mm"),
];
const RECORDING: [(&str, &str, bool); 2] = [
    ("solver-radiation-off", "기록 안 함", false),
    ("solver-radiation-on", "기록", true),
];

pub(super) struct RadiationDraft
{
    revision: Uuid,
    source: Uuid,
    source_name: String,
    command: Uuid,
    enabled: bool,
    inputs: [Entity<Note>; FIELDS.len()],
    input_anchors: [ScrollAnchor; FIELDS.len()],
    option_focus: [FocusHandle; RECORDING.len()],
    option_anchor: ScrollAnchor,
    action_focus: [FocusHandle; 2],
    action_anchor: ScrollAnchor,
    _scroll: Vec<Subscription>,
}

impl RadiationDraft
{
    fn new(condition: &Value, revision: Uuid, scroll: &ScrollHandle, window: &mut Window,
        cx: &mut Context<Workspace>) -> Result<Self>
    {
        let source = uuid(&condition["id"]).ok_or(Error::Integrity("방사 편집의 기준 조건 ID가 없습니다."))?;
        let radiation = &condition["settings"]["radiation"];
        let inputs = std::array::from_fn(|index| {
            let (id, title, _) = FIELDS[index];
            let initial = match index
            {
                0 => &Value::Null,
                1..=3 => &radiation["frequency_hz"][index - 1],
                4 => &radiation["theta_step_deg"],
                5 => &radiation["phi_step_deg"],
                _ => &radiation["box_clearance_mm"],
            };
            let value = if initial.is_number() { initial.to_string() } else { String::new() };
            let tab = if index == 0 { 34 } else { 36 + index as isize };
            cx.new(|cx| Note::new(id, title, cx).with_tab_index(tab).with_value(value))
        });
        let input_anchors = std::array::from_fn(|_| ScrollAnchor::for_handle(scroll.clone()));
        let option_anchor = ScrollAnchor::for_handle(scroll.clone());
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
        let option_focus = std::array::from_fn(|index| focus(35 + index as isize, &option_anchor));
        let action_focus = std::array::from_fn(|index| focus(43 + index as isize, &action_anchor));
        Ok(Self { revision, source, source_name: text(&condition["name"]).to_owned(), command: Uuid::new_v4(),
            enabled: radiation.is_object(), inputs, input_anchors, option_focus, option_anchor, action_focus, action_anchor,
            _scroll: subscriptions })
    }

    pub(super) fn render(&self, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        div().flex().flex_col().gap_2()
            .child(section_title("새 방사 기록 조건 편집"))
            .child(label("solver-radiation-source", format!("기준 조건 {}", self.source_name)))
            .child(self.input(0))
            .child(div().id("solver-radiation-enable").anchor_scroll(Some(self.option_anchor.clone()))
                .flex().flex_wrap().gap_2().role(Role::Group).aria_label("NF2FF 방사 기록 선택")
                .children(RECORDING.into_iter().enumerate().map(|(index, (id, title, enabled))| {
                    let selected = self.enabled == enabled;
                    control(id, title, 35 + index as isize).track_focus(&self.option_focus[index]).role(Role::RadioButton)
                        .aria_selected(selected).when(selected, |button| button.bg(rgb(0xdceaf8)))
                        .on_click(cx.listener(move |view, _, _, cx| view.set_radiation_enabled(enabled, cx)))
                })))
            .when(self.enabled, |pane| pane
                .child(div().flex().flex_wrap().gap_2().children((1..=3).map(|index| self.input(index))))
                .child(label("solver-radiation-allowed-steps", "각도 간격은 5°, 10°, 15°, 30°를 지원합니다.".to_owned()))
                .child(div().flex().flex_wrap().gap_2().children((4..=5).map(|index| self.input(index))))
                .child(self.input(6)))
            .when_some(error, |pane, error| pane.child(div().id("solver-radiation-edit-error").accessibility_id("solver-radiation-edit-error")
                .role(Role::Alert).aria_label(error.to_owned()).child(error.to_owned())))
            .child(div().id("solver-radiation-actions").anchor_scroll(Some(self.action_anchor.clone())).flex().flex_wrap().gap_2()
                .child(control("solver-radiation-apply", "새 방사 조건 적용", 43).track_focus(&self.action_focus[0])
                    .on_click(cx.listener(|view, _, window, cx| view.apply_radiation_draft(window, cx))))
                .child(control("solver-radiation-cancel", "취소", 44).track_focus(&self.action_focus[1])
                    .on_click(cx.listener(|view, _, window, cx| view.cancel_radiation_draft(window, cx)))))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" && view.conditions.as_ref().and_then(|view| view.radiation_draft.as_ref())
                    .is_some_and(|draft| !draft.composing(cx))
                {
                    view.cancel_radiation_draft(window, cx);
                    cx.stop_propagation();
                }
            }))
    }

    fn input(&self, index: usize) -> gpui::Stateful<Div>
    {
        div().id(("solver-radiation-input-group", index)).anchor_scroll(Some(self.input_anchors[index].clone()))
            .flex_1().min_w(px(220.)).child(self.inputs[index].clone())
    }

    fn composing(&self, cx: &Context<Workspace>) -> bool
    {
        self.inputs.iter().any(|input| input.read(cx).committed_value().is_none())
    }

    /// @brief 비워 둔 선택 주파수와 자동 폐곡면은 저장 원문에서 생략한다.
    fn request(&self, cx: &Context<Workspace>) -> Result<Option<Value>>
    {
        if !self.enabled
        {
            return Ok(None);
        }
        let [_, first, second, third, theta, phi, clearance] = self.inputs.each_ref().map(|input| input.read(cx).value().trim());
        let mut frequencies = vec![output_number(first, FREQUENCY_PATH)?];
        if !second.is_empty() || !third.is_empty()
        {
            frequencies.push(output_number(second, "settings.radiation.frequency_hz[1]")?);
        }
        if !third.is_empty()
        {
            frequencies.push(output_number(third, "settings.radiation.frequency_hz[2]")?);
        }
        let step = |input: &str, path| input.parse::<u64>().map_err(|_| Error::FieldContext {
            cause: Box::new(Error::Unit("각도 간격을 정수로 입력하십시오.")), path,
        });
        let mut request = json!({"frequency_hz":frequencies,"theta_step_deg":step(theta, FIELDS[4].2)?,
            "phi_step_deg":step(phi, FIELDS[5].2)?});
        if !clearance.is_empty()
        {
            request["box_clearance_mm"] = output_number(clearance, FIELDS[6].2)?;
        }
        Ok(Some(request))
    }

    fn apply(&self, project: &mut Project, cx: &Context<Workspace>) -> Result<MoveReceipt>
    {
        if self.composing(cx)
        {
            return Err(Error::Conflict("입력 중인 문자 조합을 완료하십시오."));
        }
        let request = self.request(cx)?;
        project.apply_desktop_solver_radiation(self.revision, self.source, self.command, self.inputs[0].read(cx).value(), request.as_ref())
    }

    fn focus_error(&self, error: &Error, window: &mut Window, cx: &mut Context<Workspace>) -> String
    {
        if let Error::FieldContext { path, .. } = error
        {
            let index = match *path
            {
                "settings.radiation.frequency_hz[1]" => Some(2),
                "settings.radiation.frequency_hz[2]" => Some(3),
                _ => FIELDS.iter().position(|(_, _, field)| field == path),
            };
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
    pub(super) fn open_radiation_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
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
        match RadiationDraft::new(condition, revision, &self.scroll, window, cx)
        {
            Ok(draft) =>
            {
                self.scroll.set_offset(Default::default());
                draft.inputs[0].read(cx).focus.clone().focus(window, cx);
                view.radiation_draft = Some(draft);
                view.error = None;
            }
            Err(error) => view.error = Some(error.to_string()),
        }
        cx.notify();
    }

    fn set_radiation_enabled(&mut self, enabled: bool, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if let Some(draft) = &mut view.radiation_draft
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

    fn apply_radiation_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some(draft) = &view.radiation_draft else
        {
            return;
        };
        self.scroll.set_offset(Default::default());
        match draft.apply(&mut self.project, cx)
        {
            Ok(receipt) =>
            {
                view.pending = Some((draft.command, receipt.new_revision));
                view.radiation_draft = None;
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

    fn cancel_radiation_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if let Some(view) = &mut self.conditions
        {
            if view.radiation_draft.as_ref().is_some_and(|draft| draft.composing(cx))
            {
                return;
            }
            view.radiation_draft = None;
            view.error = None;
            view.radiation_focus.focus(window, cx);
            cx.notify();
        }
    }
}

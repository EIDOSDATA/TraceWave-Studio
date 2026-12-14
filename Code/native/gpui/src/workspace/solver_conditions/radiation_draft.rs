//! @brief NF2FF 기록 주파수와 폐곡면 설정을 새 이름의 조건으로 편집한다.

use super::{Workspace, control, departure::AppliedInput, label, output_controls::choice, rows, section_title, text, uuid};
use crate::note::Note;
use crate::workspace::{FocusTarget, TargetDeparture, input_review::Comparison};
use gpui::{Context, Div, Entity, FocusHandle, KeyDownEvent, Role, Window, div, prelude::*};
use serde_json::Value;
use tracewave_core::{Error, MoveReceipt, Project, Result};
use uuid::Uuid;

mod departure;
mod feedback;
mod values;

pub(super) use feedback::guidance;

const FREQUENCY_PATH: &str = "settings.radiation.frequency_hz";
const FIELDS: [(&str, &str, &str); 7] = [
    ("solver-radiation-name", "새 조건 이름", "condition.name"),
    ("solver-radiation-hz-1", "주파수 1 (Hz)", FREQUENCY_PATH),
    ("solver-radiation-hz-2", "주파수 2 (Hz, 선택)", "settings.radiation.frequency_hz[1]"),
    ("solver-radiation-hz-3", "주파수 3 (Hz, 선택)", "settings.radiation.frequency_hz[2]"),
    ("solver-radiation-theta-step", "극각 θ 간격 (°)", "settings.radiation.theta_step_deg"),
    ("solver-radiation-phi-step", "방위각 φ 간격 (°)", "settings.radiation.phi_step_deg"),
    ("solver-radiation-clearance-mm", "기판과 폐곡면 사이 거리 (mm)", "settings.radiation.box_clearance_mm"),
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
    band: [f64; 2],
    initial: [String; FIELDS.len()],
    initial_enabled: bool,
    rejected: Option<(Vec<Comparison>, FocusHandle)>,
    input_focus: [FocusTarget; FIELDS.len()],
    option_focus: [FocusTarget; RECORDING.len()],
    action_focus: [FocusTarget; 2],
}

impl RadiationDraft
{
    /// @brief 읽어 온 해석 대역과 원문을 고정하고 변경한 항목만 새 조건에 담는다.
    fn new(condition: &Value, revision: Uuid, window: &mut Window,
        cx: &mut Context<Workspace>) -> Result<Self>
    {
        let source = uuid(&condition["id"]).ok_or(Error::Integrity("방사 편집의 기준 조건 ID가 없습니다."))?;
        let radiation = &condition["settings"]["radiation"];
        let frequency = &condition["settings"]["frequency_hz"];
        let [Some(start), Some(stop)] = ["start", "stop"].map(|key| frequency[key].as_f64()) else
        {
            return Err(Error::Integrity("기준 조건에 해석 대역이 없습니다."));
        };
        let inputs = std::array::from_fn(|index|
        {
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
        let initial = inputs.each_ref().map(|input| input.read(cx).value().to_owned());
        let enabled = radiation.is_object();
        let input_focus = inputs.each_ref().map(|input| FocusTarget::for_input(input.read(cx).focus.clone(), window, cx));
        let option_focus = std::array::from_fn(|index| FocusTarget::new(35 + index as isize, window, cx));
        let action_focus = std::array::from_fn(|index| FocusTarget::new(43 + index as isize, window, cx));
        Ok(Self
        {
            revision, source, source_name: text(&condition["name"]).to_owned(), command: Uuid::new_v4(),
            enabled, band: [start, stop], inputs, initial, initial_enabled: enabled, rejected: None,
            input_focus, option_focus, action_focus,
        })
    }

    /// @brief 같은 초안에서 거절된 값에만 오류를 붙이고 숨은 입력과 Tab 순서를 분리한다.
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
            .child(section_title("새 방사 기록 조건 편집"))
            .child(label("solver-radiation-source", format!("기준 조건 {}", self.source_name)))
            .child(self.input(0, error))
            .child(div().id("solver-radiation-enable").flex().flex_wrap().gap_2()
                .role(Role::Group).aria_label("NF2FF 방사 기록 선택")
                .children(RECORDING.into_iter().enumerate().map(|(index, (id, title, enabled))|
                {
                    self.option_focus[index].track(choice(id, title, 35 + index as isize, self.enabled == enabled)
                        .on_click(cx.listener(move |view, _, _, cx| view.set_radiation_enabled(enabled, cx))))
                })))
            .when(self.enabled, |pane| pane
                .child(label("solver-radiation-band", format!(
                    "{}~{} Hz 안에서 작은 값부터 최대 3개까지 입력하세요.", self.band[0], self.band[1])))
                .child(div().flex().flex_wrap().gap_2().children((1..=3).map(|index| self.input(index, error))))
                .child(label("solver-radiation-allowed-steps", "각도 간격은 5°, 10°, 15°, 30°를 지원합니다.".to_owned()))
                .child(div().flex().flex_wrap().gap_2().children((4..=5).map(|index| self.input(index, error))))
                .child(label("solver-radiation-auto", "거리를 비우면 폐곡면을 자동 배치합니다.".to_owned()))
                .child(self.input(6, error)))
            .children(feedback::other(error))
            .child(div().id("solver-radiation-actions").flex().flex_wrap().gap_2()
                .child(self.action_focus[0].track(control("solver-radiation-apply", "새 방사 조건 적용", 43)
                    .on_click(cx.listener(|view, _, window, cx| view.apply_radiation_draft(window, cx)))))
                .child(self.action_focus[1].track(control("solver-radiation-cancel", "취소", 44)
                    .on_click(cx.listener(|view, _, window, cx| view.cancel_radiation_draft(window, cx))))))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx|
            {
                if event.keystroke.key == "escape" && view.conditions.as_ref().and_then(|view| view.radiation_draft.as_ref())
                    .is_some_and(|draft| !draft.composing(cx))
                {
                    view.cancel_radiation_draft(window, cx);
                    cx.stop_propagation();
                }
            }))
    }

    /// @brief 문자 조합 도중에 버튼이 초안의 값을 숨기지 않게 한다.
    fn composing(&self, cx: &Context<Workspace>) -> bool
    {
        self.inputs.iter().any(|input| input.read(cx).committed_value().is_none())
    }

    /// @brief 코어에서 기준 개정과 전체 조건을 검증한 뒤 새 명령을 적용한다.
    fn apply(&self, project: &mut Project, cx: &Context<Workspace>) -> Result<MoveReceipt>
    {
        if self.composing(cx)
        {
            return Err(Error::Conflict("입력 중인 문자 조합을 완료하십시오."));
        }
        let request = self.request(cx)?;
        project.apply_desktop_solver_radiation(self.revision, self.source, self.command, self.inputs[0].read(cx).value(), request.as_ref())
    }
}

impl Workspace
{
    /// @brief 현재 선택과 저장 개정에 연결된 방사 기록 양식을 연다.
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
        match RadiationDraft::new(condition, revision, window, cx)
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

    /// @brief 기록을 껐다가 켜도 기존 입력과 수치 표현을 보존한다.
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
                draft.rejected = None;
                view.error = None;
                cx.notify();
            }
        }
    }

    /// @brief 적용과 저장의 경계에서 새 조건 ID와 수정 중이던 값을 유지한다.
    pub(super) fn apply_radiation_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        let Some(view) = &mut self.conditions else
        {
            return;
        };
        let Some(draft) = &mut view.radiation_draft else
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
                view.radiation_draft = None;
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

    /// @brief 편집 취소와 Esc도 작업 전환과 같은 확인 절차를 따른다.
    fn cancel_radiation_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    {
        if !self.request_target_departure(TargetDeparture::Dismiss, window, cx)
        {
            self.discard_radiation_draft(window, cx);
        }
    }

    /// @brief 명시적으로 버리거나 실제 변경이 없을 때만 기준 조건으로 복귀한다.
    pub(in crate::workspace) fn discard_radiation_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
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

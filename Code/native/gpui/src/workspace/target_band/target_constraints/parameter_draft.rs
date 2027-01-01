//! @brief 선택한 목표의 매개변수 하한·상한과 무차원 정수 제약을 편집한다.

use super::{Workspace, control, field, label, section_title, text};
use super::draft::{LimitDraft, LimitMode};
use super::parameter_check::ParameterField;
use crate::{note::Note, scroll_target::Target};
use gpui::{Context, Div, Entity, Role, ScrollHandle, Window, div, prelude::*, rgb};
use serde_json::{Map, Value, json};
use tracewave_core::{Error, Result};
use uuid::Uuid;

mod feedback;

use feedback::Feedback;

const LIMITS: [&str; 2] = ["minimum", "maximum"];

pub(super) struct ParameterDraft
{
    pub(super) command: Uuid,
    name: String,
    feedback: Feedback,
    limits: [LimitDraft; LIMITS.len()],
    integer_allowed: bool,
    initial_integer: bool,
    integer: bool,
    integer_target: Target,
    reason: Entity<Note>,
    scroll: ScrollHandle,
    actions: [Target; 3],
}

impl ParameterDraft
{
    /// @brief 매개변수의 원래 두 한계와 표시 단위, 변경 전에 선택한 목표를 유지한다.
    pub(super) fn new(selection: &Value, scroll: ScrollHandle, window: &mut Window, cx: &mut Context<Workspace>) -> Self
    {
        let fields = &selection["fields"];
        let name = text(&selection["name"]).to_owned();
        let limits = std::array::from_fn(|index| LimitDraft::new(fields, LIMITS[index],
            120 + index as isize * 5, &scroll, window, cx));
        let initial_integer = field(fields, "integer").as_bool().unwrap_or(false);
        let integer_allowed = selection["evaluated"]["dimension"] == "dimensionless";
        let reason = cx.new(|cx| Note::new("target-parameter-draft-reason", "변경 사유", cx).with_tab_index(170));
        let reason_focus = reason.read(cx).focus.clone();
        let actions = [reason_focus, cx.focus_handle().tab_index(171).tab_stop(true),
            cx.focus_handle().tab_index(172).tab_stop(true)].map(|focus| Target::new(focus, window, cx));
        Self
        {
            command: Uuid::new_v4(),
            name,
            feedback: Feedback::new(selection, &limits, &reason, cx),
            limits,
            integer_allowed,
            initial_integer,
            integer: initial_integer,
            integer_target: Target::new(cx.focus_handle().tab_index(150).tab_stop(true), window, cx),
            reason,
            scroll,
            actions,
        }
    }

    /// @brief 하한과 상한의 순서 오류는 양쪽에, 수치와 사유 오류는 해당 칸에 표시한다.
    pub(super) fn render(&self, context: Div, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        let command = self.command;
        let issues = self.issues(cx);
        let limits = div().flex().flex_wrap().gap_2().children(self.limits.iter().enumerate().map(|(index, limit)|
        {
            limit.render(LIMITS[index], 120 + index as isize * 5,
                move |view, mode, window, cx|
                {
                    if view.accepts_parameter_draft(command)
                    {
                        view.set_parameter_limit_mode(index, mode, window, cx);
                    }
                }, cx)
                .when_some(issues.limit_alert(index, limit), |card, alert| card.border_color(rgb(0x942b1b)).child(alert))
        }));
        let integer_text = if self.integer { "정수 제약 사용 중" } else { "정수 제약 사용" };
        let actions = div().w_full().flex().flex_col().gap_2()
            .child(self.reason.clone())
            .when_some(issues.reason_alert(), |panel, alert| panel.child(alert))
            .when_some(error, |panel, error| panel.child(div().id("target-parameter-draft-error")
                .accessibility_id("target-parameter-draft-error").role(Role::Alert)
                .aria_label(error.to_owned()).child(crate::workspace::input_review::input_detail(error).to_owned())))
            .child(div().flex().flex_wrap().gap_2()
                .child(control("target-parameter-draft-apply", "매개변수 제약 적용", 171)
                    .track_focus(&self.actions[1].focus)
                    .on_click(cx.listener(move |view, _, window, cx|
                    {
                        if view.accepts_parameter_draft(command)
                        {
                            view.apply_target_parameter_constraint(window, cx);
                        }
                    })))
                .child(control("target-parameter-draft-cancel", "취소", 172)
                    .track_focus(&self.actions[2].focus)
                    .on_click(cx.listener(move |view, _, window, cx|
                    {
                        if view.accepts_parameter_draft(command)
                        {
                            view.cancel_target_parameter_constraint(window, cx);
                        }
                    }))));
        let actions = self.actions.iter().fold(actions, |panel, target| target.track(&self.scroll, panel));
        let form = div().id(format!("target-parameter-draft-{command}")).w_full().flex().flex_col().gap_2()
            .child(section_title("목표 매개변수 제약 편집"))
            .child(context)
            .child(label("target-parameter-draft-name", self.name.clone()))
            .child(limits)
            .when(self.integer_allowed, |panel| panel.child(self.integer_target.track(&self.scroll, div().flex().child(
                control("target-parameter-draft-integer", integer_text, 150).role(Role::CheckBox).track_focus(&self.integer_target.focus)
                    .aria_label(if self.integer { "무차원 정수 제약 · 사용" } else { "무차원 정수 제약 · 적용 안 함" })
                    .aria_toggled(if self.integer { gpui::accesskit::Toggled::True } else { gpui::accesskit::Toggled::False })
                    .when(self.integer, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(move |view, _, _, cx|
                    {
                        if view.accepts_parameter_draft(command)
                        {
                            view.toggle_parameter_integer_constraint(cx);
                        }
                    }))))))
            .when(!self.integer_allowed, |panel| panel.child(label("target-parameter-draft-integer-hint",
                "정수 제약은 무차원 매개변수에서 설정할 수 있습니다.".to_owned())))
            .child(actions)
            .child(label("target-parameter-draft-preserved",
                "한계를 변경해도 매개변수의 수식과 평가값은 유지됩니다.".to_owned()));
        div().w_full().child(form)
    }

    pub(super) fn focus_field(&self, field: Option<ParameterField>, window: &mut Window, cx: &mut Context<Workspace>)
    {
        match field
        {
            None => self.limits[0].focus(window, cx),
            Some(ParameterField::Minimum) => self.limits[0].focus_value(window, cx),
            Some(ParameterField::Maximum) => self.limits[1].focus_value(window, cx),
            Some(ParameterField::Integer) => self.integer_target.focus.focus(window, cx),
        }
    }

    pub(super) fn set_mode(&mut self, index: usize, mode: LimitMode, window: &mut Window, cx: &mut Context<Workspace>)
    {
        if self.limits[index].set_mode(mode, window, cx)
        {
            self.feedback.mode_selected(index);
        }
    }

    pub(super) fn toggle_integer(&mut self)
    {
        if self.integer_allowed
        {
            self.integer = !self.integer;
        }
    }

    pub(super) fn changes(&self, cx: &Context<Workspace>) -> Result<(Value, String)>
    {
        let mut values = Map::new();
        for (key, limit) in LIMITS.into_iter().zip(&self.limits)
        {
            limit.write_changes(key, &mut values, cx)?;
        }
        if self.integer != self.initial_integer
        {
            values.insert("integer".to_owned(), json!(self.integer));
        }
        if values.is_empty()
        {
            return Err(Error::Conflict("변경한 매개변수 제약 입력이 없습니다."));
        }
        let reason = self.reason.read(cx).committed_value().map(str::trim)
            .ok_or(Error::Schema("변경 사유의 입력 조합을 마치십시오."))?.to_owned();
        Ok((Value::Object(values), reason))
    }
}

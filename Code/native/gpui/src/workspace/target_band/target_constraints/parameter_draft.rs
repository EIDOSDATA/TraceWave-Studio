//! @brief 선택한 목표의 매개변수 하한·상한과 무차원 정수 제약을 편집한다.

use super::{Workspace, control, field, label, section_title, text};
use super::draft::{LimitDraft, LimitMode};
use super::parameter_check::ParameterField;
use crate::{note::Note, workspace::scroll_focus};
use gpui::{Context, Div, Entity, FocusHandle, Role, ScrollAnchor, ScrollHandle, Subscription, Window, div, prelude::*, rgb};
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
    integer_focus: FocusHandle,
    reason: Entity<Note>,
    actions_anchor: ScrollAnchor,
    _scroll_focus: Subscription,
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
        let actions_anchor = ScrollAnchor::for_handle(scroll);
        let scroll_focus = scroll_focus(&reason.read(cx).focus.clone(), &actions_anchor, window, cx);
        limits[0].focus(window, cx);
        Self
        {
            command: Uuid::new_v4(),
            name,
            feedback: Feedback::new(selection, &limits, &reason, cx),
            limits,
            integer_allowed,
            initial_integer,
            integer: initial_integer,
            integer_focus: cx.focus_handle().tab_index(150).tab_stop(true),
            reason,
            actions_anchor,
            _scroll_focus: scroll_focus,
        }
    }

    /// @brief 하한과 상한의 순서 오류는 양쪽에, 수치와 사유 오류는 해당 칸에 표시한다.
    pub(super) fn render(&self, context: Div, error: Option<&str>, cx: &mut Context<Workspace>) -> Div
    {
        let issues = self.issues(cx);
        let limits = div().flex().flex_wrap().gap_2().children(self.limits.iter().enumerate().map(|(index, limit)|
        {
            limit.render(LIMITS[index], 120 + index as isize * 5,
                move |view, mode, window, cx| view.set_parameter_limit_mode(index, mode, window, cx), cx)
                .when_some(issues.limit_alert(index, limit), |card, alert| card.border_color(rgb(0x942b1b)).child(alert))
        }));
        let integer_text = if self.integer { "정수 제약 사용 중" } else { "정수 제약 사용" };
        div().w_full().flex().flex_col().gap_2().child(section_title("목표 매개변수 제약 편집"))
            .child(context)
            .child(label("target-parameter-draft-name", self.name.clone()))
            .child(limits)
            .when(self.integer_allowed, |panel| panel.child(div().flex().child(
                control("target-parameter-draft-integer", integer_text, 150).role(Role::CheckBox).track_focus(&self.integer_focus)
                    .aria_label("무차원 정수 제약")
                    .aria_toggled(if self.integer { gpui::accesskit::Toggled::True } else { gpui::accesskit::Toggled::False })
                    .when(self.integer, |button| button.bg(rgb(0xdceaf8)))
                    .on_click(cx.listener(|view, _, _, cx| view.toggle_parameter_integer_constraint(cx))))))
            .when(!self.integer_allowed, |panel| panel.child(label("target-parameter-draft-integer-hint",
                "정수 제약은 무차원 매개변수에서 설정할 수 있습니다.".to_owned())))
            .child(div().id("target-parameter-draft-actions").anchor_scroll(Some(self.actions_anchor.clone())).flex().flex_col().gap_2()
                .child(self.reason.clone())
                .when_some(issues.reason_alert(), |panel, alert| panel.child(alert))
                .when_some(error, |panel, error| panel.child(div().id("target-parameter-draft-error")
                    .accessibility_id("target-parameter-draft-error").role(Role::Alert)
                    .aria_label(error.to_owned()).child(crate::workspace::input_review::input_detail(error).to_owned())))
                .child(div().flex().gap_2()
                    .child(control("target-parameter-draft-apply", "매개변수 제약 적용", 171)
                        .on_click(cx.listener(|view, _, window, cx| view.apply_target_parameter_constraint(window, cx))))
                    .child(control("target-parameter-draft-cancel", "취소", 172)
                        .on_click(cx.listener(|view, _, window, cx| view.cancel_target_parameter_constraint(window, cx))))))
    }

    pub(super) fn focus_field(&self, field: ParameterField, window: &mut Window, cx: &mut Context<Workspace>)
    {
        match field
        {
            ParameterField::Minimum => self.limits[0].focus_value(window, cx),
            ParameterField::Maximum => self.limits[1].focus_value(window, cx),
            ParameterField::Integer => self.integer_focus.focus(window, cx),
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

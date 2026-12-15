//! @brief 목표 매개변수의 단위와 한계 순서를 적용 전에 확인하고 교정할 위치를 정한다.

use super::{LIMITS, LimitDraft, Note, ParameterDraft, Workspace};
use crate::workspace::input_review::rule_alert as alert;
use gpui::{App, Context, Div, Entity, Stateful, Subscription, Window};
use serde_json::Value;
use std::{cell::Cell, rc::Rc};
use tracewave_core::{Error, Project};

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

const PREFIX: &str = "target-parameter-draft";

pub(super) struct Feedback
{
    dimension: String,
    saved: [Option<f64>; 2],
    checked: bool,
    last: Rc<Cell<usize>>,
    _watches: Vec<Subscription>,
}

impl Feedback
{
    /// @brief 초점이나 선택 영역만 바뀌어도 마지막으로 수정한 경계를 유지한다.
    pub(super) fn new(selection: &Value, limits: &[LimitDraft; 2], reason: &Entity<Note>,
        cx: &mut Context<Workspace>) -> Self
    {
        let last = Rc::new(Cell::new(0));
        let mut watches = Vec::new();
        for (index, limit) in limits.iter().enumerate()
        {
            let mut previous = limit.input.read(cx).value().to_owned();
            let changed = last.clone();
            watches.push(cx.observe(&limit.input, move |_, note, cx|
            {
                if let Some(text) = note.read(cx).committed_value()
                {
                    if previous != text
                    {
                        changed.set(index);
                        previous = text.to_owned();
                    }
                }
                cx.notify();
            }));
        }
        watches.push(cx.observe(reason, |_, _, cx| cx.notify()));
        Self
        {
            dimension: selection["evaluated"]["dimension"].as_str().unwrap_or_default().to_owned(),
            saved: LIMITS.map(|key| selection["limits_si"][key].as_f64()),
            checked: false,
            last,
            _watches: watches,
        }
    }

    /// @brief 미정이던 한계를 직접 입력으로 바꿀 때도 바꾼 쪽을 기억한다.
    pub(super) fn mode_selected(&self, index: usize)
    {
        self.last.set(index);
    }
}

#[derive(Default)]
pub(super) struct Issues
{
    numbers: [Option<Error>; 2],
    order: Option<Error>,
    reason: Option<Error>,
    first: Option<usize>,
}

impl Issues
{
    /// @brief 미정·적용 제외·조합 중인 칸은 건너뛰고, 수정하지 않은 한계는 저장된 SI 값으로 비교한다.
    fn inspect(dimension: &str, saved: [Option<f64>; 2], entries: [Option<(&str, bool)>; 2],
        units: [&str; 2], reason: Option<&str>, last: usize) -> Self
    {
        let mut issues = Self::default();
        let mut bounds = [None; 2];
        for (index, entry) in entries.iter().enumerate()
        {
            let Some((value, changed)) = entry else
            {
                continue;
            };
            if !changed
            {
                bounds[index] = saved[index];
                continue;
            }
            match Project::desktop_parameter_bound_si(value, units[index], dimension)
            {
                Ok(number) => bounds[index] = Some(number),
                Err(error) => issues.numbers[index] = Some(error),
            }
        }
        issues.first = issues.numbers.iter().position(Option::is_some);
        if let [Some(lower), Some(upper)] = bounds
        {
            issues.order = Project::check_desktop_parameter_order(lower, upper).err();
            if issues.order.is_some()
            {
                issues.first = Some(match entries
                {
                    [Some((_, true)), Some((_, false))] => 0,
                    [Some((_, false)), Some((_, true))] => 1,
                    _ => last,
                });
            }
        }
        issues.reason = reason.and_then(|value| Project::check_desktop_rule_reason(value.trim()).err());
        issues
    }

    /// @brief 순서가 뒤집힌 경우 각 칸에서 어느 방향으로 바로잡아야 하는지 알린다.
    pub(super) fn limit_alert(&self, index: usize, limit: &LimitDraft) -> Option<Stateful<Div>>
    {
        let error = self.numbers[index].as_ref().or(self.order.as_ref())?;
        let title = format!("{} ({})", limit.title, limit.unit);
        let guidance = self.order.as_ref().map(|_| ["상한 이하로 입력하십시오.", "하한 이상으로 입력하십시오."][index]);
        Some(alert(PREFIX, LIMITS[index], &title, error, guidance))
    }

    /// @brief 수치 오류와 함께 발생한 사유 오류도 한 번에 알린다.
    pub(super) fn reason_alert(&self) -> Option<Stateful<Div>>
    {
        Some(alert(PREFIX, "reason", "변경 사유", self.reason.as_ref()?, None))
    }
}

impl ParameterDraft
{
    /// @brief 적용을 시도한 뒤에만 현재 확정된 입력으로 안내를 갱신한다.
    pub(super) fn issues(&self, cx: &App) -> Issues
    {
        if !self.feedback.checked
        {
            return Issues::default();
        }
        Issues::inspect(&self.feedback.dimension, self.feedback.saved,
            self.limits.each_ref().map(|limit| limit.direct_value(cx)),
            self.limits.each_ref().map(|limit| limit.unit.as_str()),
            self.reason.read(cx).committed_value(), self.feedback.last.get())
    }

    /// @brief 숫자는 즉시 덮어쓸 수 있도록 선택하고 사유는 기존 원문을 유지한다.
    pub(in crate::workspace::target_band::target_constraints) fn check_inputs(&mut self,
        window: &mut Window, cx: &mut Context<Workspace>) -> bool
    {
        self.feedback.checked = true;
        let issues = self.issues(cx);
        if let Some(index) = issues.first
        {
            self.limits[index].correct(window, cx);
            return false;
        }
        if issues.reason.is_some()
        {
            self.reason.read(cx).focus.clone().focus(window, cx);
            return false;
        }
        true
    }
}

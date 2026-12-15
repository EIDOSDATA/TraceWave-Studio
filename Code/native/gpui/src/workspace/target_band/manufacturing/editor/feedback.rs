//! @brief 제조 규칙 초안의 수치와 문자열 오류를 각 입력 위치에 표시한다.

use super::{Draft, LimitDraft, Note, Project, Workspace};
use super::super::super::target_constraints::rule_alert;
use gpui::{App, Context, Div, Entity, Stateful, Subscription, Window};
use tracewave_core::Error;

const PREFIX: &str = "manufacturing-draft";

/// @brief 숨긴 수치와 조합 중인 원문은 검사하지 않고 변경된 직접 입력만 환산한다.
pub(super) fn limit_error(key: &str, unit: &str, entry: Option<(&str, bool)>) -> Option<Error>
{
    let (value, true) = entry? else
    {
        return None;
    };
    Project::check_desktop_manufacturing_limit(key, value, unit).err()
}

/// @brief 저장 경로와 동일하게 앞뒤 공백을 포함한 확정 원문을 검사한다.
pub(super) fn text_error(key: &str, entered: Option<&str>) -> Option<Error>
{
    let text = entered?;
    match key
    {
        "reason" => Project::check_desktop_rule_reason(text).err(),
        _ => Project::check_desktop_rule_text(key, text).err(),
    }
}

impl Draft
{
    /// @brief 적용을 한 번 시도하면 입력이 바뀔 때마다 고친 칸의 안내를 갱신한다.
    pub(super) fn observe_inputs(limits: &[(String, LimitDraft)], fields: [&Entity<Note>; 3],
        cx: &mut Context<Workspace>) -> Vec<Subscription>
    {
        limits.iter().map(|(_, limit)| &limit.input).chain(fields).map(|input|
        {
            cx.observe(input, |view, _, cx|
            {
                if view.target_band.as_ref().and_then(|band| band.manufacturing.as_ref())
                    .and_then(|panel| panel.draft.as_ref()).is_some_and(|draft| draft.checked)
                {
                    cx.notify();
                }
            })
        }).collect()
    }

    /// @brief 수치 오류에 항목 이름과 표시 단위를 함께 제공한다.
    pub(super) fn limit_alert(&self, key: &str, limit: &LimitDraft, cx: &App) -> Option<Stateful<Div>>
    {
        if !self.checked
        {
            return None;
        }
        let error = limit_error(key, &limit.unit, limit.direct_value(cx))?;
        Some(rule_alert(PREFIX, key, &limit.input_title(), &error, None))
    }

    /// @brief 규칙 이름·자료 개정·사유의 각 글자 수 제한을 해당 입력 아래에 안내한다.
    pub(super) fn text_alert(&self, key: &str, input: &Entity<Note>, cx: &App) -> Option<Stateful<Div>>
    {
        if !self.checked
        {
            return None;
        }
        let error = text_error(key, input.read(cx).committed_value())?;
        let (title, guidance) = match key
        {
            "name" => ("규칙 묶음 이름", Some("규칙 묶음 이름을 1자 이상 256자 이내로 입력하십시오.")),
            "version" => ("자료 개정", Some("자료 개정을 1자 이상 128자 이내로 입력하십시오.")),
            _ => ("변경 사유", None),
        };
        Some(rule_alert(PREFIX, key, title, &error, guidance))
    }

    /// @brief 조합이 끝난 뒤 화면 순서상 첫 오류로 이동하고 수치만 바로 대체할 수 있게 선택한다.
    pub(super) fn check_inputs(&mut self, window: &mut Window, cx: &mut Context<Workspace>) -> bool
    {
        self.checked = true;
        for (key, input) in [("name", &self.name), ("version", &self.version)]
        {
            if text_error(key, input.read(cx).committed_value()).is_some()
            {
                input.read(cx).focus.clone().focus(window, cx);
                return false;
            }
        }
        for (key, limit) in &self.limits
        {
            if limit_error(key, &limit.unit, limit.direct_value(cx)).is_some()
            {
                limit.correct(window, cx);
                return false;
            }
        }
        if text_error("reason", self.reason.read(cx).committed_value()).is_some()
        {
            self.reason.read(cx).focus.clone().focus(window, cx);
            return false;
        }
        true
    }
}

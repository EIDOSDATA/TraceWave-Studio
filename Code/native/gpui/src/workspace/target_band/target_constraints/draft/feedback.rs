//! @brief 기판 한계를 적용하기 전에 잘못된 각 입력을 표시하고 첫 오류부터 교정한다.

use super::{BOARD_LIMITS, ConstraintDraft, LimitDraft, LimitMode, Note, Workspace};
use crate::workspace::input_review::input_detail;
use gpui::{App, Context, Div, Entity, Role, Stateful, Subscription, Window, div, prelude::*, rgb};
use tracewave_core::{Error, Project};

/// @brief 하단의 공통 진단과 구별하고 읽기 도구에 항목명과 단위도 전달한다.
fn alert(key: &str, title: &str, error: Error) -> Stateful<Div>
{
    let message = crate::core_display::error(&error);
    let advice = if key == "reason"
    {
        "변경 사유를 1자 이상 512자 이내로 입력하십시오."
    }
    else
    {
        input_detail(&message)
    };
    let id = format!("target-rule-draft-warning-{key}");
    let banner = div().id(id.clone()).accessibility_id(id).role(Role::Alert)
        .aria_label(format!("{title} · {advice}")).text_sm().text_color(rgb(0x942b1b))
        .bg(rgb(0xffeeee)).border_l_2().border_color(rgb(0x942b1b)).px_2().py_1()
        .child(advice.to_owned());
    crate::tool_icons::hint(banner, title, &message, None)
}

/// @brief 숨겨진 이전 수치와 입력기 조합 중인 값은 직접 입력의 오류로 표시하지 않는다.
fn check_direct_limit(key: &str, mode: LimitMode, value: Option<&str>, unit: &str) -> Option<Error>
{
    if mode != LimitMode::Value
    {
        return None;
    }
    Project::check_desktop_board_limit(key, value?.trim(), unit).err()
}

impl ConstraintDraft
{
    /// @brief 한 번 적용을 시도한 뒤에는 해당 초안의 수치와 사유가 바뀔 때 경고도 갱신한다.
    pub(super) fn observe_inputs(limits: &[LimitDraft], reason: &Entity<Note>,
        cx: &mut Context<Workspace>) -> Vec<Subscription>
    {
        limits.iter().map(|limit| &limit.input).chain([reason]).map(|input|
        {
            cx.observe(input, |workspace, _, cx|
            {
                if workspace.target_band.as_ref().and_then(|band| band.constraints.as_ref())
                    .and_then(|rules| rules.draft.as_ref()).is_some_and(|draft| draft.checked)
                {
                    cx.notify();
                }
            })
        }).collect()
    }

    /// @brief 미정과 적용 제외를 숫자로 처리하지 않고 조합 중에는 선택 범위를 바꾸지 않는다.
    fn limit_error(&self, index: usize, cx: &App) -> Option<Error>
    {
        let limit = &self.limits[index];
        if !self.checked
        {
            return None;
        }
        let value = limit.input.read(cx).committed_value();
        if limit.initial_mode == limit.mode && value.map(str::trim) == Some(limit.initial_value.as_str())
        {
            return None;
        }
        check_direct_limit(BOARD_LIMITS[index], limit.mode, value, &limit.unit)
    }

    /// @brief 저장 요청과 같은 공백 제거를 거친 사유만 검사한다.
    fn reason_error(&self, cx: &App) -> Option<Error>
    {
        if !self.checked
        {
            return None;
        }
        Project::check_desktop_rule_reason(self.reason.read(cx).committed_value()?.trim()).err()
    }

    /// @brief 한계값 아래에 해당 오류를 표시한다. 선택 모드를 바꾸면 숨긴 값은 검사하지 않는다.
    pub(super) fn limit_alert(&self, index: usize, cx: &App) -> Option<Stateful<Div>>
    {
        let error = self.limit_error(index, cx)?;
        let limit = &self.limits[index];
        let title = format!("{} ({})", limit.title, limit.unit);
        Some(alert(BOARD_LIMITS[index], &title, error))
    }

    /// @brief 규칙 사유의 안내를 실제 입력 바로 아래에 연결한다.
    pub(super) fn reason_alert(&self, cx: &App) -> Option<Stateful<Div>>
    {
        Some(alert("reason", "변경 사유", self.reason_error(cx)?))
    }

    /// @brief 전체 원문이 확정된 뒤 첫 오류로 이동하고 숫자에 한해 바로 덮어쓸 수 있게 한다.
    pub(in crate::workspace::target_band::target_constraints) fn check_inputs(&mut self,
        window: &mut Window, cx: &mut Context<Workspace>) -> bool
    {
        self.checked = true;
        for (index, limit) in self.limits.iter().enumerate()
        {
            if self.limit_error(index, cx).is_some()
            {
                limit.focus_value(window, cx);
                limit.input.update(cx, |note, cx| note.select_for_correction(window, cx));
                return false;
            }
        }
        if self.reason_error(cx).is_some()
        {
            self.reason.read(cx).focus.clone().focus(window, cx);
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests
{
    use super::*;

    /// @brief 잘못된 초안을 숨긴 동안은 경고가 사라지고 직접 입력으로 복귀하면 다시 검사한다.
    #[test]
    fn only_visible_committed_board_inputs_show_diagnostics()
    {
        for key in BOARD_LIMITS
        {
            for mode in [LimitMode::Missing, LimitMode::NotApplicable]
            {
                assert!(check_direct_limit(key, mode, Some("-1"), "mm").is_none());
            }
            assert!(check_direct_limit(key, LimitMode::Value, None, "mm").is_none());
            assert!(check_direct_limit(key, LimitMode::Value, Some("-1"), "mm").is_some());
            assert!(check_direct_limit(key, LimitMode::Value, Some("1_0"), "mm").is_none());
        }
    }

    /// @brief 미정 모드와 수치 칸을 비우거나 영으로 지정하는 동작은 구별한다.
    #[test]
    fn direct_zero_and_empty_are_not_missing_limits()
    {
        for value in ["", " ", "0", "0.00", "길이"]
        {
            let key = "board_height_max";
            assert!(check_direct_limit(key, LimitMode::Value, Some(value), "mm").is_some());
            assert!(check_direct_limit(key, LimitMode::Missing, Some(value), "mm").is_none());
        }
    }
}

//! @brief 문제표와 통합 검사표가 수치와 사유의 교정 위치를 공유한다.

use super::{Div, Error, Result, RuleEditor};
use crate::workspace::input_review::{input_detail, rule_alert};
use gpui::{App, Stateful};
use tracewave_core::Project;

const PREFIX: &str = "problem-rule";
const REASON: &str = "변경 사유를 1자 이상 512자 이내로 입력하십시오.";

impl RuleEditor
{
    /// @brief 변경 여부는 표시 원문으로 비교하고 범위는 코어에서 저장과 같은 단위로 판정한다.
    pub(super) fn check_quantity(&self, value: &str) -> Result<()>
    {
        if value == self.initial
        {
            return Err(Error::Conflict("기존 값과 다른 수치를 입력하십시오."));
        }
        self.input.check_value(value, &self.unit)
    }

    /// @brief 적용 시도 전과 저장만 남은 상태에서는 입력 경고를 만들지 않는다.
    pub(super) fn value_issue(&self, cx: &App) -> Option<Error>
    {
        if !self.rejected || self.session.applied.is_some()
        {
            return None;
        }
        self.check_quantity(self.value.read(cx).committed_value()?).err()
    }

    /// @brief 사유의 조합과 공백을 바꾸지 않고 확정된 글자만 검사한다.
    pub(super) fn reason_issue(&self, cx: &App) -> Option<Error>
    {
        if !self.rejected || self.session.applied.is_some()
        {
            return None;
        }
        Project::check_desktop_rule_reason(self.reason.read(cx).committed_value()?).err()
    }

    /// @brief 이탈 확인에는 첫 오류의 항목과 해결 방법을 한 줄로 제공한다.
    pub(super) fn correction(&self, cx: &App) -> Option<String>
    {
        if let Some(error) = self.value_issue(cx)
        {
            let message = crate::core_display::error(&error);
            return Some(format!("{} · {}", self.title, input_detail(&message)));
        }
        self.reason_issue(cx).map(|_| REASON.to_owned())
    }

    /// @brief 입력 오류가 사라지는 즉시 해당 수량 아래의 경고도 숨긴다.
    pub(super) fn value_alert(&self, cx: &App) -> Option<Stateful<Div>>
    {
        let error = self.value_issue(cx)?;
        Some(rule_alert(PREFIX, "value", &self.title, &error, None))
    }

    /// @brief 수치와 사유 양쪽을 잘못 입력한 경우에도 각각 교정 방법을 표시한다.
    pub(super) fn reason_alert(&self, cx: &App) -> Option<Stateful<Div>>
    {
        let error = self.reason_issue(cx)?;
        Some(rule_alert(PREFIX, "reason", "변경 사유", &error, Some(REASON)))
    }
}

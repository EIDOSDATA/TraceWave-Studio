//! @brief 외부 회로의 수량 오류를 같은 소자의 원문과 연결하고 교정할 때 입력 초점을 복원한다.

use super::{App, Context, Div, Draft, Element, Error, Project, Result, Uuid, Value, Window, Workspace, json};
use gpui::{FocusHandle, Role, Stateful, div, prelude::*, rgb};

#[cfg(test)]
mod tests;

/// @brief 거절한 값은 소자에 보관해 앞의 소자가 삭제돼도 안내가 다른 입력으로 옮겨가지 않게 한다.
pub(super) struct Rejection
{
    text: String,
    advice: &'static str,
}

/// @brief 양수 조건은 표시 단위에 관계없이 코어가 반환한 SI 값에 적용한다.
fn positive_advice(converted: &Value) -> Option<&'static str>
{
    let si = converted["quantity"]["value_si"].as_f64()?;
    (si <= 0.0).then_some("0보다 큰 값을 입력하세요. 미정이면 비워 두세요.")
}

/// @brief 개정 충돌과 같은 회로 전체 문제는 개별 소자의 오류로 처리하지 않는다.
fn conversion_advice(error: &Error) -> Option<&'static str>
{
    match error
    {
        Error::Schema(_) => Some("0.5 또는 5E-1처럼 숫자를 입력하세요."),
        Error::Resource(_) => Some("숫자가 표현 범위를 벗어났습니다. 크기와 지수를 확인하세요."),
        Error::Unit(_) => Some("값과 단위를 확인한 뒤 다시 변환하세요."),
        _ => None,
    }
}

/// @brief 코어가 거절한 경로에서만 원인을 찾는다. 숫자 변환과 양수 검사는 서로 다른 단계다.
fn rejected_row(
    path: &str, values: impl IntoIterator<Item = Result<Value>>,
) -> Option<(usize, &'static str)>
{
    let positive = match path
    {
        "definition.elements.value" => true,
        "quantity" | "quantity.text" | "quantity.value_si" | "quantity.display_unit" => false,
        _ => return None,
    };
    for (index, converted) in values.into_iter().enumerate()
    {
        match converted
        {
            Err(error) if !positive => return Some((index, conversion_advice(&error)?)),
            Err(_) => return None,
            Ok(value) =>
            {
                if positive && let Some(advice) = positive_advice(&value)
                {
                    return Some((index, advice));
                }
            }
        }
    }
    None
}

impl Rejection
{
    /// @brief 거절된 값이 바뀔 때만 새 단위와 입력에 맞춰 안내를 갱신한다.
    fn new(text: &str, advice: &'static str) -> Self
    {
        let advice = if text.chars().count() > 128
        {
            "값을 128자 이내로 입력하세요."
        }
        else
        {
            advice
        };
        Self { text: text.to_owned(), advice }
    }

    /// @brief 단위를 바꿔도 같은 음수나 0이면 경고를 유지하고 양수 또는 미정이면 해제한다.
    fn recheck(text: &str, converted: Result<Value>) -> Option<Self>
    {
        let advice = match converted
        {
            Ok(value) => positive_advice(&value),
            Err(error) => conversion_advice(&error),
        }?;
        Some(Self::new(text, advice))
    }
}

impl Draft
{
    /// @brief 검토에 실패했을 때만 같은 개정과 단위로 수량을 읽고 첫 오류가 있는 행을 찾는다.
    pub(super) fn reject_quantity(
        &mut self, issue: &Value, project: &Project, window: &mut Window, cx: &mut Context<Workspace>,
    ) -> Option<FocusHandle>
    {
        let path = issue["details"]["field_path"].as_str()?;
        let values = self.elements.iter().map(|row|
        {
            let unit = row.displayed["display_unit"].as_str().ok_or(Error::Unit("소자 단위를 확인하세요."))?;
            row.convert(project, self.revision, unit, cx)
        });
        let (index, advice) = rejected_row(path, values)?;
        self.elements.get_mut(index)?.reject(advice, window, cx)
    }
}

impl Element
{
    /// @brief 직접 변환과 오류 위치 확인에서 동일한 코어 수량 변환을 사용한다.
    pub(super) fn convert(&self, project: &Project, revision: Uuid, unit: &str, cx: &App) -> Result<Value>
    {
        project.network_quantity(&json!({
            "expected_revision": revision, "quantity": self.quantity(cx)?, "display_unit": unit,
        }))
    }

    /// @brief 바꾸려던 단위의 단추에서 기존 표시 단위와 원문이 남아 있는 입력으로 돌아간다.
    pub(super) fn reject_conversion(
        &mut self, error: &Error, window: &mut Window, cx: &mut Context<Workspace>,
    ) -> Option<FocusHandle>
    {
        self.reject(conversion_advice(error)?, window, cx)
    }

    /// @brief 조합을 중단하지 않고 거절된 값 전체를 선택해 한 번에 교체할 수 있게 한다.
    fn reject(&mut self, advice: &'static str, window: &mut Window, cx: &mut Context<Workspace>) -> Option<FocusHandle>
    {
        self.rejected = Some(Rejection::new(self.value.value(cx).ok()?, advice));
        self.value.select_for_correction(window, cx)
    }

    /// @brief 현재 거절된 소자의 확정값만 재검사하고 다른 입력이나 한글 조합은 그대로 둔다.
    pub(super) fn refresh_rejection(&mut self, project: &Project, revision: Uuid, cx: &App)
    {
        if let Some(rejected) = &self.rejected
            && let Ok(text) = self.value.value(cx)
            && text != rejected.text
            && let Some(unit) = self.displayed["display_unit"].as_str()
        {
            self.rejected = Rejection::recheck(text, self.convert(project, revision, unit, cx));
        }
    }

    /// @brief 입력과 교정 방법을 같은 스크롤 영역에 두고 접근성 경고에 소자 번호를 포함한다.
    pub(super) fn value_alert(&self, index: usize, cx: &App) -> Option<Stateful<Div>>
    {
        let rejected = self.rejected.as_ref()?;
        if self.value.value(cx).ok()? != rejected.text
        {
            return None;
        }
        let id = format!("matching-element-{}-error", self.position);
        let message = format!("{} · {}", super::row::component_label(index, self.position), rejected.advice);
        Some(div().id(id.clone()).accessibility_id(id).role(Role::Alert).aria_label(message.clone())
            .w_full().min_w_0().p_1().rounded_sm().bg(rgb(0xfff0e8)).text_color(rgb(0x902b10)).child(message))
    }
}

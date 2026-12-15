//! @brief 입력을 교정할 때는 현재 초안을 다시 읽고 검사 작업과 저장에서 발생한 오류는 따로 보존한다.

use super::{Error, Result, StudyValues, levels, message};
use gpui::{Div, Role, Stateful, prelude::*, rgb};

#[cfg(test)]
mod tests;

/// @brief 입력값으로 다시 판단할 수 있는 문제와 작업 결과에서만 알 수 있는 문제를 구분한다.
pub(super) enum Feedback
{
    Input,
    Rejected { input: Box<StudyValues>, text: String },
    Operation(String),
}

/// @brief 격자 수준은 해당 행에서 안내하고 다른 탭에서는 같은 내용을 본문에 한 번만 표시한다.
pub(super) struct Issue
{
    pub(super) level: Option<usize>,
    text: String,
}

impl Feedback
{
    /// @brief 준비 단계에서 거절된 입력만 별도로 보관해 다른 계획에 이전 거절 사유를 붙이지 않는다.
    pub(super) fn rejection(error: &Error, input: StudyValues) -> Self
    {
        match error
        {
            Error::Geometry(_) | Error::Schema(_) | Error::Resource(_) | Error::FieldContext { .. } =>
            {
                Self::Rejected { input: Box::new(input), text: detail(error) }
            }
            _ => Self::operation(error),
        }
    }

    /// @brief 실제 작업 오류는 입력값이 같더라도 성공으로 바꾸지 않는다.
    pub(super) fn operation(error: &Error) -> Self
    {
        Self::Operation(detail(error))
    }

    /// @brief 이미 검사한 초안만 현재 오류와 대조하며 조합 중인 글자는 잘못된 숫자로 판정하지 않는다.
    pub(super) fn current(&self, draft: Option<&Result<StudyValues>>, composing: bool) -> Option<Issue>
    {
        match (self, draft)
        {
            (Self::Operation(text), _) => Some(Issue { level: None, text: text.clone() }),
            (_, _) if composing => None,
            (_, Some(Err(error))) => Some(Issue::from_input(error)),
            (Self::Rejected { input, text }, Some(Ok(current))) if input.as_ref() == current =>
            {
                Some(Issue { level: None, text: text.clone() })
            }
            _ => None,
        }
    }
}

impl Issue
{
    /// @brief 검증에 사용한 필드 경로를 화면의 수준 번호로 바꾸고 숫자 형식과 감소 순서를 구별한다.
    fn from_input(error: &Error) -> Self
    {
        if let Error::FieldContext { path, cause } = error
            && let Some(index) = levels::PATHS.iter().position(|key| key == path)
        {
            let number = index + 1;
            let text = if matches!(cause.as_ref(), Error::Unit(_))
            {
                format!("수준 {number}에 0.05~5 mm 범위의 숫자를 입력하세요.")
            }
            else if index == 0
            {
                "수준 1은 0.05~5 mm 범위로 입력하세요.".to_owned()
            }
            else
            {
                format!("수준 {number}의 격자를 0.05~5 mm 범위에서 수준 {index}보다 작게 입력하세요.")
            };
            return Self { level: Some(index), text };
        }
        Self { level: None, text: detail(error) }
    }

    /// @brief 경고의 위치를 바꾸어도 접근성 식별자와 읽어 주는 안내는 유지한다.
    pub(super) fn alert(&self) -> Stateful<Div>
    {
        message("grid-study-error", Role::Alert, self.text.clone())
            .p_2().bg(rgb(0xffefed)).text_color(rgb(0x91251e))
    }
}

/// @brief 격자 수준 외에는 기존 검사 결과와 원래 입력 위치를 유지한다.
fn detail(error: &Error) -> String
{
    let mut text = error.to_string();
    if let Error::FieldContext { path, .. } = error
    {
        text.push_str(&format!(" · {path}"));
    }
    text
}

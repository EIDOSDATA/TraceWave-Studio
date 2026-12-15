//! @brief 설계 초안의 채택 조건과 목적별 입력 검사를 독립적으로 읽는다.

use super::diagnostics::{Diagnostic, Field};
use serde_json::Value;

#[cfg(test)]
mod tests;

/// @brief 미실행, 입력 확인, 미비를 구분한다. 실제 출력·해석의 성공 판정에는 쓰지 않는다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State
{
    Unknown,
    Checked,
    Missing(u64),
}

impl State
{
    /// @brief 상태와 건수가 서로 맞지 않으면 입력을 확인했다고 표시하지 않는다.
    fn read(report: &Value) -> Self
    {
        match (report["input_status"].as_str(), report["diagnostic_count"].as_u64())
        {
            (Some("valid"), Some(0)) => Self::Checked,
            (Some("incomplete"), Some(count)) if count > 0 => Self::Missing(count),
            _ => Self::Unknown,
        }
    }

    /// @brief 같은 사유가 두 목적을 막으면 각 목적의 건수에만 반영한다.
    fn caption(self, name: &str) -> String
    {
        match self
        {
            Self::Unknown => format!("{name} 미확인"),
            Self::Checked => format!("{name} 확인"),
            Self::Missing(count) => format!("{name} 미비 {count}건"),
        }
    }
}

/// @brief 검사 요약과 상세는 같은 후보에서 만들고 목록 길이와 전체 진단 수를 구분한다.
pub(in crate::catalog_view) struct Checks
{
    pub(super) summary: String,
    pub(super) details: Vec<Diagnostic>,
    pub(super) remaining: Vec<String>,
}

impl Checks
{
    /// @brief 각 목적의 입력만 조회하고 채택 가능 여부나 경고 수로 빈 검사를 추정하지 않는다.
    pub(in crate::catalog_view) fn read(candidate: &Value) -> Self
    {
        let mut captions = Vec::new();
        let mut details = Vec::new();
        let mut remaining = Vec::new();
        for (key, purpose) in [("geometry", "형상"), ("step", "STEP"), ("em", "전자기")]
        {
            let report = &candidate["input_checks"][key];
            let state = State::read(report);
            captions.push(state.caption(purpose));
            let State::Missing(count) = state else
            {
                continue;
            };
            let rows = report["diagnostics"].as_array().map(Vec::as_slice).unwrap_or_default();
            for row in rows
            {
                details.push(Diagnostic::read(candidate, purpose, row));
            }
            let shown = rows.len() as u64;
            if count > shown
            {
                remaining.push(format!("{purpose} 입력 진단 {count}건 중 {shown}건 표시"));
            }
        }
        Self { summary: captions.join(" · "), details, remaining }
    }

    /// @brief 높이와 물성을 차례로 보완하도록 현재 후보층에서 직접 수정 가능한 문제만 제안한다.
    pub(super) fn first_edit(&self) -> Option<(usize, Field)>
    {
        for field in [Field::Thickness, Field::Material]
        {
            if let Some(index) = self.details.iter().filter_map(|item| item.layer_for(field)).min()
            {
                return Some((index, field));
            }
        }
        None
    }

    /// @brief 단면에는 이미 표시 중인 두께와 별개로 재료가 미지정인 층을 알린다.
    pub(in crate::catalog_view) fn needs_material(&self, index: usize) -> bool
    {
        self.missing(index, Field::Material)
    }

    /// @brief STEP과 전자기 입력에 동시에 필요한 두께를 층 목록에 한 번만 표시한다.
    pub(super) fn missing(&self, index: usize, field: Field) -> bool
    {
        self.details.iter().any(|item| item.layer_for(field) == Some(index))
    }
}

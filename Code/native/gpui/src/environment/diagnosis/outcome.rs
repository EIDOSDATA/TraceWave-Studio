//! @brief 검사 범위와 저장 결과를 한 기록으로 묶고 거절 사유를 진단 창에서만 사용한다.

use super::Scope;

/// @brief 두 작업자의 연결 성공 여부와 설정 파일 기록 결과는 독립적이다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::environment) enum Outcome
{
    Active,
    Candidate,
    Saved,
    Rejected(String),
}

impl Outcome
{
    /// @brief 저장 성공과 거절은 모두 진단 JSON 원래 계약의 저장 전 재검사 범위다.
    pub(in crate::environment) fn scope(&self) -> Scope
    {
        match self
        {
            Self::Active => Scope::Active,
            Self::Candidate => Scope::Candidate,
            Self::Saved | Self::Rejected(_) => Scope::Save,
        }
    }

    /// @brief 경로 편집기의 현재 안내와 무관하게 그 시점의 거절 이유만 반환한다.
    pub(super) fn reason(&self) -> Option<&str>
    {
        match self
        {
            Self::Rejected(message) => Some(message),
            _ => None,
        }
    }

    /// @brief 연결 응답이 같아도 저장 성공과 미저장을 목록에서 구별한다.
    pub(super) fn marker(&self) -> &'static str
    {
        match self
        {
            Self::Saved => " · 저장 완료",
            Self::Rejected(_) => " · 미저장",
            Self::Active | Self::Candidate => "",
        }
    }
}
